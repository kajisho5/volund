#include "watch.hpp"
#include <atomic>
#include <chrono>
#include <cstdlib>
#if defined(_WIN32)
#include <windows.h>
#else
#include <time.h>
#endif
#if defined(__GLIBC__)
#include <cerrno>
#include <malloc.h>
#endif

namespace temper {

namespace {

thread_local bool audio = false;
std::atomic<std::int64_t> began{0};  // 呼び出し中でなければ 0
std::atomic<std::uint64_t> taken{0}, freed{0};
std::atomic<std::int64_t> live{0};

std::int64_t now() { return std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count(); }

}  // namespace

Call::Call(bool isAudio) {
    began.store(now(), std::memory_order_relaxed);
    audio = isAudio;
}
Call::~Call() {
    audio = false;
    began.store(0, std::memory_order_relaxed);
}

double stuckSeconds() {
    const std::int64_t at = began.load(std::memory_order_relaxed);
    return at != 0 ? static_cast<double>(now() - at) * 1e-9 : 0.0;
}

Heap heap() { return {taken.load(std::memory_order_relaxed), freed.load(std::memory_order_relaxed), live.load(std::memory_order_relaxed)}; }

std::uint64_t threadTime() {
#if defined(_WIN32)
    ULONG64 t = 0;
    QueryThreadCycleTime(GetCurrentThread(), &t);
    return t;
#else
    timespec t{};
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t);
    return static_cast<std::uint64_t>(t.tv_sec) * 1000000000u + static_cast<std::uint64_t>(t.tv_nsec);
#endif
}

#if defined(__GLIBC__)

bool heapIsWatched() { return true; }

namespace {

void* noteTaken(void* p) {
    if (p == nullptr) return p;
    live.fetch_add(static_cast<std::int64_t>(malloc_usable_size(p)), std::memory_order_relaxed);
    if (audio) taken.fetch_add(1, std::memory_order_relaxed);
    return p;
}
void noteFreed(void* p) {
    if (p == nullptr) return;
    live.fetch_sub(static_cast<std::int64_t>(malloc_usable_size(p)), std::memory_order_relaxed);
    if (audio) freed.fetch_add(1, std::memory_order_relaxed);
}

}  // namespace

#else

bool heapIsWatched() { return false; }

#endif

}  // namespace temper

#if defined(__GLIBC__)

// 実行ファイルに同じ名前の関数があると、あとから読み込むプラグインも、OS の部品も、こちらを使う
extern "C" {

void* __libc_malloc(std::size_t);
void* __libc_calloc(std::size_t, std::size_t);
void* __libc_realloc(void*, std::size_t);
void* __libc_memalign(std::size_t, std::size_t);
void __libc_free(void*);

void* malloc(std::size_t n) noexcept { return temper::noteTaken(__libc_malloc(n)); }
void* calloc(std::size_t n, std::size_t size) noexcept { return temper::noteTaken(__libc_calloc(n, size)); }
void* memalign(std::size_t align, std::size_t n) noexcept { return temper::noteTaken(__libc_memalign(align, n)); }
void* aligned_alloc(std::size_t align, std::size_t n) noexcept { return memalign(align, n); }
int posix_memalign(void** out, std::size_t align, std::size_t n) noexcept {
    if (align % sizeof(void*) != 0 || (align & (align - 1)) != 0 || align == 0) return EINVAL;
    void* p = memalign(align, n);
    if (p == nullptr) return ENOMEM;
    *out = p;
    return 0;
}
void* realloc(void* old, std::size_t n) noexcept {
    temper::noteFreed(old);
    return temper::noteTaken(__libc_realloc(old, n));
}
void free(void* p) noexcept {
    temper::noteFreed(p);
    __libc_free(p);
}

}

#endif
