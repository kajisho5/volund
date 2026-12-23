// 覚えた音の置き場と、そのメモリを裏で用意する倉庫番（docs/spec.md 8.3）
#pragma once
#include "runtime/hint.hpp"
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

// 覚えた 1 格子の、音のほかのもの。1 度の取り寄せで全部読めるように、1 つの単位に収める
struct alignas(kLine) Note {
    Stamp before;               // その格子の前までの指紋。空なら、まだ覚えていない
    Stamp after;                // そのあとの指紋
    std::uint64_t print = 0;    // その格子に届いたものの指紋
    std::int64_t next = 0;      // 前に通ったとき、次に行った格子
    std::uint32_t nextId = 0;   // それを覚えた巻きの番号
    float tail = 0.0f;          // そのときの tail()
    std::uint8_t from = 0, to = 0;  // 格子の中で、音が入っている範囲
};
static_assert(sizeof(Note) == kLine);

// 覚えた音の 1 巻き。曲の決まった場所の、続いた 128 格子ぶん
struct Reel {
    explicit Reel(int channelCount) : channels(channelCount), sound(std::make_unique<Line[]>(static_cast<std::size_t>(channelCount) * kReel * 2)) {}
    std::int64_t place = kNowhere;  // 曲の頭から数えて何巻き目か
    std::int64_t used = 0;          // 最後に使った時（格子の通し番号）
    std::uint32_t id = 0;           // 棚に置くたびに変わる番号
    const int channels;
    Reel *newer = nullptr, *older = nullptr;
    Note notes[kReel];

    float* at(int channel, int grid) const { return sound[static_cast<std::size_t>((grid * channels + channel) * 2)].x; }
    static std::size_t bytes(int channels) { return sizeof(Reel) + static_cast<std::size_t>(channels) * kReel * kGrid * sizeof(float); }
    void clear();

private:
    struct alignas(kLine) Line {
        float x[kGrid / 2];
    };
    static_assert(sizeof(Line) == kLine);
    std::unique_ptr<Line[]> sound;
};

// 触るまで OS がメモリを割り当てない、0 の並び
template <class T>
class Zeros {
public:
    explicit Zeros(std::size_t n) : block_(std::calloc(n * sizeof(T) + kLine, 1)) {
        if (block_ == nullptr) throw std::bad_alloc();
        const auto at = reinterpret_cast<std::uintptr_t>(block_);
        at_ = reinterpret_cast<T*>((at + kLine - 1) / kLine * kLine);
    }
    ~Zeros() { std::free(block_); }
    Zeros(const Zeros&) = delete;
    Zeros& operator=(const Zeros&) = delete;
    T& operator[](std::size_t i) const { return at_[i]; }

private:
    void* block_;
    T* at_;
};

// 過ぎた 1 格子に届いたものの、指紋と、つまみの変化。いつも取っておく
struct Past {
    std::uint64_t print;
    std::uint32_t changes, count;  // つまみの変化が始まる番号と、その数
};

// 1 格子に届いたもの。追いつくときに、もう一度なぞる
struct Moment {
    Stamp before;
    std::int64_t grid;  // 曲の頭から数えた格子
    Transport transport;
    Past past;
    std::uint8_t from, to;  // 格子の中で、音が届いた範囲
    bool sideOn;
    bool whole;             // before が、音の記憶の全部を表しているか
};

// 過ぎた格子の輪。moments と sound は、製品を停めている間だけ書く
struct History {
    History(int grids, int laneCount, int knobs)
        : size(grids), changeSize(roundUp(static_cast<std::uint32_t>(grids + knobs) * 2 + 256)), lanes(laneCount),
          pasts(static_cast<std::size_t>(grids)), changes(changeSize), moments(static_cast<std::size_t>(grids)),
          sound(static_cast<std::size_t>(grids) * static_cast<std::size_t>(laneCount) * kGrid) {}
    const int size;
    const std::uint32_t changeSize;  // 2 の累乗。番号が一周しても、続きの場所になる
    const int lanes;                 // 入力とサイドチェーンのチャンネル
    Zeros<Past> pasts;
    Zeros<Change> changes;
    Zeros<Moment> moments;
    Zeros<float> sound;

    float* lanesOf(int i) const { return &sound[static_cast<std::size_t>(i) * static_cast<std::size_t>(lanes) * kGrid]; }

private:
    static std::uint32_t roundUp(std::uint32_t n) {
        std::uint32_t size = 1;
        while (size < n) size *= 2;
        return size;
    }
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
    std::size_t reelBytes() const { return Reel::bytes(channels_); }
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
    void touch(Reel* r, std::int64_t now) {                   // 使った
        r->used = now;
        if (r != newest_) raise(r);
    }
    Reel* oldest() const { return oldest_; }
    int size() const { return size_; }

private:
    void raise(Reel* r);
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
