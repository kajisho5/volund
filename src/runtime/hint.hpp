// 速さのために、コンパイラと CPU へ頼むこと。どれも、効かなくても結果は変わらない
#pragma once
#include <cstddef>
#if defined(_MSC_VER)
#include <intrin.h>
#endif

#if defined(__GNUC__)
#define VOLUND_MERGED [[gnu::flatten]]  // 中で呼ぶ関数を、ここへ広げる。毎回通る道を短くするため
#define VOLUND_APART [[gnu::noinline]]  // 広げない。たまにしか通らない道を、毎回通る道から離しておくため
#elif defined(_MSC_VER)
#define VOLUND_MERGED
#define VOLUND_APART __declspec(noinline)
#else
#define VOLUND_MERGED
#define VOLUND_APART
#endif

namespace volund::detail {

inline constexpr std::size_t kLine = 64;  // CPU がメモリを取り寄せる単位

// 次に触る所を、今の計算の裏で取り寄せておく。しばらく触っていないメモリを、順番に待たないため
inline void fetch(const void* from, std::size_t bytes) noexcept {
    const char* at = static_cast<const char*>(from);
    for (std::size_t i = 0; i < bytes; i += kLine) {
#if defined(__GNUC__)
        __builtin_prefetch(at + i, 1);
#elif defined(_M_ARM64)
        __prefetch(at + i);
#elif defined(_MSC_VER)
        _mm_prefetch(at + i, _MM_HINT_T0);
#endif
    }
}

}  // namespace volund::detail
