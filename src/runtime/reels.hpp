// 覚えた音の置き場と、そのメモリを裏で用意する倉庫番（docs/spec.md 8.3）
#pragma once
#include "runtime/knobs.hpp"
#include "runtime/print.hpp"
#include <atomic>
#include <cstdlib>
#include <memory>
#include <new>
#include <vector>

namespace volund::detail {

inline constexpr int kReel = 128;                        // 1 巻きに入る格子の数（48 kHz で 85 ms）
inline constexpr std::int64_t kNowhere = INT64_MIN;      // 曲の位置が分からない
inline constexpr std::int64_t kRest = INT64_MIN + 1;     // この格子のあと、計算を休んだ

// 覚えた音の 1 巻き。曲の決まった場所の、続いた 128 格子ぶん
struct Reel {
    std::int64_t place = kNowhere;  // 曲の頭から数えて何巻き目か
    std::int64_t used = 0;          // 最後に使った時（格子の通し番号）
    std::uint32_t id = 0;           // 棚に置くたびに変わる番号
    Reel *newer = nullptr, *older = nullptr;
    Stamp before[kReel];             // その格子の前までの指紋。空なら、まだ覚えていない
    Stamp after[kReel];              // そのあとの指紋
    std::uint64_t print[kReel];      // その格子に届いたものの指紋
    std::int64_t next[kReel];        // 前に通ったとき、次に行った格子
    std::uint32_t nextId[kReel];     // それを覚えた巻きの番号
    std::int32_t need[kReel];        // そのとき、何格子前までの音が影響していたか
    float tail[kReel];               // そのときの tail()
    std::uint8_t from[kReel], to[kReel];  // 格子の中で、音が入っている範囲
    std::unique_ptr<float[]> sound;

    float* at(int channel, int grid) const { return sound.get() + (channel * kReel + grid) * kGrid; }
    void clear();
};

// 触るまで OS がメモリを割り当てない、0 の並び
template <class T>
class Zeros {
public:
    explicit Zeros(std::size_t n) : at_(static_cast<T*>(std::calloc(n, sizeof(T)))) {
        if (at_ == nullptr) throw std::bad_alloc();
    }
    ~Zeros() { std::free(at_); }
    Zeros(const Zeros&) = delete;
    Zeros& operator=(const Zeros&) = delete;
    T& operator[](std::size_t i) const { return at_[i]; }

private:
    T* at_;
};

// 過ぎた 1 格子に届いたもの。追いつくときに、もう一度なぞる
struct Moment {
    Stamp before;
    std::uint64_t print, changes;  // changes は、つまみの変化が始まる番号
    std::int64_t grid;             // 曲の頭から数えた格子
    Transport transport;
    int changeCount;
    int need;                      // 何格子前までの音を、before に入れていたか
    std::uint8_t from, to;         // 格子の中で、音が届いた範囲
    bool sideOn;
    bool whole;                    // before が、音の記憶の全部を表しているか
};

// 過ぎた格子の輪
struct History {
    History(int grids, int laneCount, int knobs)
        : size(grids), changeSize(static_cast<std::uint64_t>(grids + knobs) * 2 + 256), lanes(laneCount),
          moments(static_cast<std::size_t>(grids)), changes(static_cast<std::size_t>(changeSize)),
          sound(static_cast<std::size_t>(grids) * static_cast<std::size_t>(laneCount) * kGrid) {}
    const int size;
    const std::uint64_t changeSize;
    const int lanes;  // 入力とサイドチェーンのチャンネル
    Zeros<Moment> moments;
    Zeros<Change> changes;
    Zeros<float> sound;

    float* lane(int i, int lane) const { return &sound[(static_cast<std::size_t>(i) * static_cast<std::size_t>(lanes) + static_cast<std::size_t>(lane)) * kGrid]; }
};

// 1 本のスレッドから、もう 1 本のスレッドへ渡す
template <class T, unsigned N>
class Pipe {
public:
    ~Pipe() {
        while (T* x = pop()) delete x;
    }
    bool full() const { return to_.load(std::memory_order_relaxed) - from_.load(std::memory_order_acquire) == N; }  // 渡す側
    bool push(T* x) {
        if (full()) return false;
        const unsigned to = to_.load(std::memory_order_relaxed);
        slots_[to % N] = x;
        to_.store(to + 1, std::memory_order_release);
        return true;
    }
    T* pop() {
        const unsigned from = from_.load(std::memory_order_relaxed);
        if (from == to_.load(std::memory_order_acquire)) return nullptr;
        T* x = slots_[from % N];
        from_.store(from + 1, std::memory_order_release);
        return x;
    }
    int size() const { return static_cast<int>(to_.load(std::memory_order_acquire) - from_.load(std::memory_order_acquire)); }

private:
    std::atomic<unsigned> from_{0}, to_{0};
    T* slots_[N] = {};
};

// 1 個のプラグインが、倉庫番から受け取る口。音声スレッドは、待つこともメモリを確保することもない
class Supply {
public:
    Supply(double rate, int channels, int lanes, int knobs);

    // 音声スレッド
    void askReels(bool on) { wants_.store(on, std::memory_order_relaxed); }
    void askHistory(int grids) { grids_.store(grids, std::memory_order_relaxed); }  // この長さの輪がほしい
    Reel* reel() { return reels_.pop(); }
    History* history() { return histories_.pop(); }
    bool canReturn() const { return !oldReels_.full(); }
    void giveBack(Reel* r) { oldReels_.push(r); }
    void giveBack(History* h) { oldHistories_.push(h); }  // 受け取った数より多くは返さないので、あふれない
    int quota() const { return quota_.load(std::memory_order_relaxed); }  // 何巻きまで持ってよいか

    // 倉庫番
    bool wants() const { return wants_.load(std::memory_order_relaxed); }
    std::size_t reelBytes() const;
    void serve(int quota);

private:
    int channels_, lanes_, knobs_, stock_;
    int given_ = 0, givenGrids_ = 0;
    std::atomic<int> grids_{0}, quota_{0};
    std::atomic<bool> wants_{false};
    Pipe<Reel, 32> reels_, oldReels_;
    Pipe<History, 4> histories_, oldHistories_;
};

// 倉庫番。重い製品が 1 つでも動いている間だけ、0.1 秒ごとに見回って、足りないものを用意する
class Warehouse {
public:
    static std::shared_ptr<Warehouse> open();
    static constexpr std::size_t kLimit = std::size_t{256} << 20;  // 全部で使ってよいメモリ

    Warehouse();
    ~Warehouse();
    void join(Supply& s);
    void leave(Supply& s);

private:
    struct Works;
    std::unique_ptr<Works> works_;
};

// 曲の場所から、覚えた音を引く表。同じ場所を、設定違いなどで何通りか覚えておける
class Cabinet {
public:
    static constexpr int kWays = 4;

    Cabinet();
    ~Cabinet();
    Cabinet(const Cabinet&) = delete;
    Cabinet& operator=(const Cabinet&) = delete;

    template <class F>
    void each(std::int64_t place, F f) const {
        const Drawer& d = drawer(place);
        for (int i = 0; i < kSeats; ++i)
            if (d.place[i] == place) f(*d.reel[i]);
    }
    bool full(std::int64_t place) const;                      // この引き出しに、もう席がない
    Reel* oldestAt(std::int64_t place) const;                 // この引き出しで、いちばん長く使っていないもの
    void put(Reel* r, std::int64_t place, std::int64_t now);  // 席があるときだけ呼ぶ
    void take(Reel* r);                                       // 表から外す
    void touch(Reel* r, std::int64_t now);                    // 使った
    Reel* oldest() const { return oldest_; }
    int size() const { return size_; }

private:
    static constexpr int kSeats = 8, kDrawers = 512;
    struct Drawer {
        std::int64_t place[kSeats];
        Reel* reel[kSeats];
    };
    Drawer& drawer(std::int64_t place) const { return drawers_[static_cast<std::size_t>(place) % kDrawers]; }

    std::unique_ptr<Drawer[]> drawers_;
    Reel *newest_ = nullptr, *oldest_ = nullptr;
    int size_ = 0;
    std::uint32_t serial_ = 0;
};

}  // namespace volund::detail
