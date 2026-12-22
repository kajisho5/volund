// 音声スレッドの間だけ、極端に小さい数を 0 として扱う（計算が急に重くなるのを防ぐ）
#pragma once
#include <cstdint>
#if defined(__SSE__) || defined(_M_X64)
#include <xmmintrin.h>
#endif

namespace volund::detail {

class NoDenormals {
public:
    NoDenormals(const NoDenormals&) = delete;
    NoDenormals& operator=(const NoDenormals&) = delete;
#if defined(__SSE__) || defined(_M_X64)
    NoDenormals() : old_(_mm_getcsr()) { _mm_setcsr(old_ | 0x8040u); }
    ~NoDenormals() { _mm_setcsr(old_); }

private:
    unsigned int old_;
#elif defined(__aarch64__) && !defined(_MSC_VER)
    NoDenormals() {
        asm volatile("mrs %0, fpcr" : "=r"(old_));
        asm volatile("msr fpcr, %0" : : "r"(old_ | (1ull << 24)));
    }
    ~NoDenormals() { asm volatile("msr fpcr, %0" : : "r"(old_)); }

private:
    std::uint64_t old_ = 0;
#else
#error "この CPU での、極端に小さい数の扱いが決まっていない"
#endif
};

}  // namespace volund::detail
