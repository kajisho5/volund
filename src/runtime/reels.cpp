#include "runtime/reels.hpp"
#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <mutex>
#include <thread>

namespace volund::detail {

void Reel::clear() {
    place = kNowhere;
    newer = older = nullptr;
    std::fill_n(before, kReel, Stamp{});
}

// ---- 受け取り口 -------------------------------------------------------------

Supply::Supply(double rate, int channels, int lanes, int knobs)
    : channels_(channels), lanes_(lanes), knobs_(knobs), stock_(std::min(30, 2 + static_cast<int>(rate * 0.3 / (kReel * kGrid)))) {}

std::size_t Supply::reelBytes() const { return sizeof(Reel) + static_cast<std::size_t>(channels_) * kReel * kGrid * sizeof(float); }

void Supply::serve(int quota) {
    quota_.store(quota, std::memory_order_relaxed);
    while (Reel* r = oldReels_.pop()) delete r, --given_;
    while (History* h = oldHistories_.pop()) delete h;
    while (wants() && given_ < quota && reels_.size() < stock_) {
        auto r = std::make_unique<Reel>();
        r->sound = std::make_unique<float[]>(static_cast<std::size_t>(channels_) * kReel * kGrid);  // 0 を書くので、音声スレッドで初めて触ることにならない
        r->clear();
        reels_.push(r.release());
        ++given_;
    }
    const int grids = grids_.load(std::memory_order_relaxed);
    if (grids > givenGrids_ && histories_.size() == 0) {
        histories_.push(new History(grids, lanes_, knobs_));
        givenGrids_ = grids;
    }
}

// ---- 倉庫番 -----------------------------------------------------------------

struct Warehouse::Works {
    std::mutex lock;
    std::condition_variable bell;
    std::vector<Supply*> clients;
    bool closing = false;
    std::thread keeper;
};

std::shared_ptr<Warehouse> Warehouse::open() {
    static std::mutex lock;
    static std::weak_ptr<Warehouse> shared;
    const std::lock_guard<std::mutex> hold(lock);
    std::shared_ptr<Warehouse> w = shared.lock();
    if (!w) shared = w = std::make_shared<Warehouse>();
    return w;
}

Warehouse::Warehouse() : works_(std::make_unique<Works>()) {
    works_->keeper = std::thread([w = works_.get()] {
        std::unique_lock<std::mutex> hold(w->lock);
        while (!w->closing) {
            std::size_t busy = 0;
            for (const Supply* s : w->clients) busy += s->wants();
            for (Supply* s : w->clients) s->serve(static_cast<int>(kLimit / s->reelBytes() / std::max<std::size_t>(1, busy)));
            w->bell.wait_for(hold, std::chrono::milliseconds(100));
        }
    });
}

Warehouse::~Warehouse() {
    {
        const std::lock_guard<std::mutex> hold(works_->lock);
        works_->closing = true;
    }
    works_->bell.notify_all();
    works_->keeper.join();
}

void Warehouse::join(Supply& s) {
    const std::lock_guard<std::mutex> hold(works_->lock);
    works_->clients.push_back(&s);
}

void Warehouse::leave(Supply& s) {
    const std::lock_guard<std::mutex> hold(works_->lock);
    works_->clients.erase(std::remove(works_->clients.begin(), works_->clients.end(), &s), works_->clients.end());
}

// ---- 表 ---------------------------------------------------------------------

Cabinet::Cabinet() : drawers_(std::make_unique<Drawer[]>(kDrawers)) {
    for (int i = 0; i < kDrawers; ++i) std::fill_n(drawers_[static_cast<std::size_t>(i)].place, kSeats, kNowhere);
}

Cabinet::~Cabinet() {
    while (Reel* r = oldest_) take(r), delete r;
}

bool Cabinet::full(std::int64_t place) const {
    const Drawer& d = drawer(place);
    return std::find(d.place, d.place + kSeats, kNowhere) == d.place + kSeats;
}

Reel* Cabinet::oldestAt(std::int64_t place) const {
    const Drawer& d = drawer(place);
    Reel* old = nullptr;
    for (int i = 0; i < kSeats; ++i)
        if (d.place[i] != kNowhere && (old == nullptr || d.reel[i]->used < old->used)) old = d.reel[i];
    return old;
}

void Cabinet::touch(Reel* r, std::int64_t now) {
    r->used = now;
    if (r == newest_) return;
    if (r->newer != nullptr) r->newer->older = r->older;
    if (r->older != nullptr) r->older->newer = r->newer;
    if (r == oldest_) oldest_ = r->newer;
    r->newer = nullptr;
    r->older = newest_;
    if (newest_ != nullptr) newest_->newer = r;
    newest_ = r;
    if (oldest_ == nullptr) oldest_ = r;
}

void Cabinet::take(Reel* r) {
    Drawer& d = drawer(r->place);
    for (int i = 0; i < kSeats; ++i)
        if (d.reel[i] == r) d.reel[i] = nullptr, d.place[i] = kNowhere;
    if (r->newer != nullptr) r->newer->older = r->older;
    if (r->older != nullptr) r->older->newer = r->newer;
    if (r == oldest_) oldest_ = r->newer;
    if (r == newest_) newest_ = r->older;
    r->clear();
    --size_;
}

void Cabinet::put(Reel* r, std::int64_t place, std::int64_t now) {
    Drawer& d = drawer(place);
    const auto i = std::find(d.place, d.place + kSeats, kNowhere) - d.place;
    d.place[i] = r->place = place;
    d.reel[i] = r;
    r->id = ++serial_;
    ++size_;
    touch(r, now);
}

}  // namespace volund::detail
