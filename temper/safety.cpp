// R：実時間の安全の検査
#include "check.hpp"
#include "watch.hpp"
#include <cstdio>
#include <limits>
#if defined(__linux__)
#include <unistd.h>
#endif

namespace temper {

namespace {

// ---- R01 音声スレッドでの確保 -----------------------------------------------

Result allocations(const Bench& b) {
    if (!heapIsWatched()) return skipped(say("この OS では、まだ確保を数えられない", "Allocations cannot be counted on this OS yet"));
    const auto settings = b.settings(2);
    for (std::size_t n = 0; n < settings.size(); ++n) {
        const auto p = b.ready(settings[n].values, 512);
        const Heap before = heap();
        std::string where;
        const auto during = [&](const char* ja, const char* en) {
            const Heap now = heap();
            if (where.empty() && (now.taken != before.taken || now.freed != before.freed)) where = pick(ja, en);
        };
        Take take = b.take(b.noise(0.5, 1));
        play(*p, take, {512, 64, 1, 0, 480});
        during("ふつうの再生", "plain playback");

        Random r(5);
        take.curves = b.moves(r, settings[n].values, take.in.frames());
        play(*p, take, {512, 100});
        during("つまみを動かしたとき", "moving the parameters");

        for (std::size_t i = 0; i < b.params().size(); ++i)
            if (b.restarts(static_cast<int>(i))) take.curves.push_back({static_cast<int>(i), {{0, 0.0}, {1, 1.0}, {40, 1.0}, {41, 0.0}}});
        play(*p, take);
        during("作り直しが要るつまみを動かしたとき", "moving a parameter that needs a restart");
        take.curves.clear();

        play(*p, b.take(b.silence(1.0)));
        play(*p, take);
        during("無音と、音が戻ったとき", "silence and the return of sound");

        take.transport = [](std::int64_t at) { return Transport{at % 8192 == 0, at / 3, static_cast<double>(at % 2000), static_cast<double>(at), -1.0, 3, 0}; };
        for (auto& x : take.in.channels) x[1000] = std::numeric_limits<float>::quiet_NaN(), x[3000] = 3.4e38f;
        play(*p, take, {4096});
        during("異常な入力とテンポ、長いブロック", "broken input, odd transport and long blocks");

        std::vector<unsigned char> data;
        if (p->save(data) && p->load(data, 4096)) play(*p, b.take(b.noise(0.1, 2)));
        during("読み込みのあと", "after loading a state");

        p->reset();
        p->stop();
        during("reset() と停止", "reset() and stopping");

        const Heap after = heap();
        if (static_cast<double>(after.taken - before.taken + after.freed - before.freed) <= b.limit(0.0)) continue;
        return failed(say("音声スレッドでメモリを確保した", "Memory was allocated on the audio thread"),
                      say("確保 %s 回、解放 %s 回（最初は%s、%s）", "%s allocations, %s frees (first during %s, %s)", count(static_cast<double>(after.taken - before.taken)).c_str(),
                          count(static_cast<double>(after.freed - before.freed)).c_str(), where.c_str(), settings[n].name.c_str()),
                      say("%g 回", "%g times", b.limit(0.0)));
    }
    return passed(say("0 回", "0 times"));
}

// ---- R05 開け閉め -----------------------------------------------------------

std::int64_t mappedBytes() {
#if defined(__linux__)
    long pages = 0;
    if (std::FILE* f = std::fopen("/proc/self/statm", "r")) {
        if (std::fscanf(f, "%ld", &pages) != 1) pages = 0;
        std::fclose(f);
    }
    return static_cast<std::int64_t>(pages) * sysconf(_SC_PAGESIZE);
#else
    return 0;
#endif
}

Result openAndClose(const Bench& b) {
    if (!heapIsWatched()) return skipped(say("この OS では、まだ使用量を測れない", "Memory use cannot be measured on this OS yet"));
    constexpr int kTimes = 100, kEvery = 10, kFirst = 50;  // 初めのうちは、OS が使い回すために取っておく分が増える
    const auto settings = b.settings(3);
    std::vector<std::int64_t> heaps, maps;
    heaps.reserve(kTimes), maps.reserve(kTimes);
    for (int i = 1; i <= kTimes; ++i) {
        {
            const auto p = b.ready(settings[static_cast<std::size_t>(i) % settings.size()].values);
            play(*p, b.take(b.noise(0.05, 1)));
            std::vector<unsigned char> data;
            if (p->save(data)) p->load(data, 4096);
            play(*p, b.take(b.noise(0.01, 1)));
        }
        if (i < kFirst || i % kEvery != 0) continue;
        heaps.push_back(heap().live);
        maps.push_back(mappedBytes());
    }
    for (const auto* sizes : {&heaps, &maps}) {
        const bool grows = std::adjacent_find(sizes->begin(), sizes->end(), [](auto a, auto c) { return c <= a; }) == sizes->end();
        const double each = static_cast<double>(sizes->back() - sizes->front()) / (kTimes - kFirst);
        if (!grows || each <= b.limit(0.0)) continue;
        return failed(say("開け閉めのたびに、使うメモリが増える", "Memory use grows each time the product is opened"), say("1 回につき約 %s バイト", "about %s bytes each time", count(each).c_str()),
                      b.relaxed() ? say("1 回につき %g バイトまで", "at most %g bytes each time", b.limit(0.0)) : say("増え続けない", "no continued growth"));
    }
    return passed(say("50 回目から 100 回目で %s バイト増えた", "%s bytes more from the 50th to the 100th time", count(static_cast<double>(heaps.back() - heaps.front())).c_str()));
}

}  // namespace

const std::vector<Item> kSafetyItems = {{"R01", allocations}, {"R05", openAndClose}};

}  // namespace temper
