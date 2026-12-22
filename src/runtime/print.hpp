// 指紋：音と設定から作る短い番号。同じ指紋なら、同じ音が出るとみなす（docs/spec.md 8.3）
#pragma once
#include "volund/volund.hpp"
#include <cstring>
#if !defined(__SIZEOF_INT128__)
#include <intrin.h>
#endif

namespace volund::detail {

// 64 ビットどうしを掛けて、上半分と下半分を重ねる。1 ビットの違いが全体に広がる
inline std::uint64_t mix(std::uint64_t a, std::uint64_t b) noexcept {
#if defined(__SIZEOF_INT128__)
    __extension__ using Wide = unsigned __int128;
    const Wide r = static_cast<Wide>(a) * b;
    return static_cast<std::uint64_t>(r) ^ static_cast<std::uint64_t>(r >> 64);
#elif defined(_M_ARM64)
    return (a * b) ^ __umulh(a, b);
#else
    std::uint64_t high = 0;
    const std::uint64_t low = _umul128(a, b, &high);
    return low ^ high;
#endif
}

inline constexpr std::uint64_t kSalt[] = {0x9E3779B97F4A7C15u, 0xD1B54A32D192ED03u, 0x8CB92BA72F3D8DD7u, 0xAEF17502108EF2D9u, 0xF1357AEA2E62A9C5u};

inline std::uint64_t printOf(const float* x, int n, std::uint64_t seed) noexcept {
    std::uint64_t a = seed ^ kSalt[0], b = seed ^ kSalt[1];
    const auto eight = [&](const float* at) {
        std::uint64_t w[4];
        std::memcpy(w, at, sizeof w);
        a = mix(w[0] ^ kSalt[2], w[1] ^ a);
        b = mix(w[2] ^ kSalt[3], w[3] ^ b);
    };
    int i = 0;
    for (; i + 8 <= n; i += 8) eight(x + i);
    if (i < n) {
        float rest[8] = {};
        std::memcpy(rest, x + i, static_cast<std::size_t>(n - i) * sizeof(float));
        eight(rest);
    }
    return mix(a ^ static_cast<std::uint64_t>(n), b ^ kSalt[4]);
}

struct Stamp {
    std::uint64_t a = 0, b = 0;
    bool operator==(const Stamp& k) const noexcept { return a == k.a && b == k.b; }
    bool empty() const noexcept { return a == 0 && b == 0; }
};

constexpr std::uint64_t under(std::uint64_t odd) noexcept {  // かけると 1 になる数（2^64 で割った余りの世界で）
    std::uint64_t x = odd;
    for (int i = 0; i < 6; ++i) x *= 2u - odd * x;
    return x;
}

// 続いた格子の指紋を 1 つにまとめたもの。新しい格子を足し、いちばん古い格子を外せる。
// Σ 指紋 × kBase^(何格子前か) を、2^64 で割った余り。2 組持って 128 ビットにする
class Chain {
public:
    // 途中から数え始める
    void start() noexcept {
        for (int i = 0; i < 2; ++i) sum_[i] = 0, top_[i] = kUnder[i];
        marked_ = false;
    }
    // 空の状態から数え始める。mark が違えば、そのあとが同じでも違うものになる
    void start(std::uint64_t mark) noexcept {
        start();
        mark_ = mark;
        marked_ = true;
        for (int i = 0; i < 2; ++i) sum_[i] = mark ^ kSalt[i];
    }
    void add(std::uint64_t print) noexcept {
        for (int i = 0; i < 2; ++i) {
            sum_[i] = sum_[i] * kBase[i] + print;
            top_[i] *= kBase[i];
        }
    }
    void drop(std::uint64_t oldest) noexcept {
        for (int i = 0; i < 2; ++i) {
            sum_[i] -= oldest * top_[i];
            if (marked_) sum_[i] -= (mark_ ^ kSalt[i]) * top_[i] * kBase[i];
            top_[i] *= kUnder[i];
        }
        marked_ = false;
    }
    bool marked() const noexcept { return marked_; }  // 始まりからの全部が入っているか
    Stamp stamp() const noexcept { return {sum_[0], sum_[1]}; }

private:
    static constexpr std::uint64_t kBase[2] = {0xE7037ED1A0B428DBu, 0xA0761D6478BD642Fu};
    static constexpr std::uint64_t kUnder[2] = {under(kBase[0]), under(kBase[1])};
    std::uint64_t sum_[2] = {}, top_[2] = {}, mark_ = 0;  // top_ は、いちばん古い格子に掛かっている数
    bool marked_ = false;
};

}  // namespace volund::detail
