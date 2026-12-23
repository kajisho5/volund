#include "runtime/knobs.hpp"
#include "runtime/values.hpp"
#include <algorithm>
#include <cmath>

namespace volund::detail {

namespace {
constexpr double kTiny = 1e-6;      // ホスト値の差がこれより小さければ、急な変化とはみなさない
constexpr double kSameSlope = 0.1;  // 傾きの違いがこの割合までなら、1 本の線とみなす
}  // namespace

// ---- 届いた変化 -------------------------------------------------------------

void Inbox::add(const ParamInfo& info) {
    seats_.push_back({&info, tidyHost(info, defaultHost(info))});
    changes_.resize(seats_.size());
}

Change& Inbox::change(int i) {
    Seat& s = seats_[static_cast<std::size_t>(i)];
    if (s.at < 0) {
        s.at = count_++;
        changes_[static_cast<std::size_t>(s.at)] = {i, false, s.wanted, 0.0, 0.0};
    }
    return changes_[static_cast<std::size_t>(s.at)];
}

void Inbox::set(int i, double x) {
    Seat& s = seats_[static_cast<std::size_t>(i)];
    x = tidyHost(*s.info, x);
    if (x == s.wanted) return;
    change(i).goal = s.wanted = x;
}

// 同じ傾きが続いているあいだは 1 本の線とみなし、次の格子の頭までで、いちばん長い線を覚えておく
void Inbox::along(int i, double moved, double samples) {
    if (moved == 0.0) return;
    Change& c = change(i);
    if (std::fabs(moved * c.length - c.moved * samples) <= kSameSlope * std::fabs(c.moved * samples)) {
        c.moved += moved;
        c.length += samples;
    } else if (samples > c.length) {
        c.moved = moved;
        c.length = samples;
    }
}

void Inbox::jump(int i, double x) {
    Seat& s = seats_[static_cast<std::size_t>(i)];
    Change& c = change(i);
    c.goal = s.wanted = tidyHost(*s.info, x);
    c.jump = true;
}

void Inbox::forget() {
    for (int k = 0; k < count_; ++k) seats_[static_cast<std::size_t>(changes_[static_cast<std::size_t>(k)].knob)].at = -1;
    count_ = 0;
}

// ---- 格子の頭 ---------------------------------------------------------------

void Knobs::add(const ParamInfo& info, ParamBase& p) {
    Slot s;
    s.info = &info;
    s.p = &p;
    Access::info(p) = &info;
    aim(s, tidyHost(info, defaultHost(info)));
    jumpSlot(s);
    slots_.push_back(s);
    moving_.resize(slots_.size());
}

void Knobs::prepare(double rate) {
    std::size_t all = 0;
    for (Slot& s : slots_) {
        s.width = Access::ranged(*s.p) ? std::max(0.0, rate * static_cast<double>(s.info->smoothMs) * 0.001 / kGrid) : 0.0;
        s.span = static_cast<int>(std::ceil(s.width));
        all += static_cast<std::size_t>(s.span);
        s.window = s.at = 0;
        s.sum = 0;
    }
    past_.assign(all, 0);
    for (Slot& s : slots_) s.past = past_.data() + (all -= static_cast<std::size_t>(s.span));
}

int Knobs::reach() const {
    int most = 0;
    for (const Slot& s : slots_) most = std::max(most, s.span);
    return 3 * most;
}

bool Knobs::arrived() const {
    for (int m = 0; m < movingCount_; ++m) {
        const Slot& s = slots_[static_cast<std::size_t>(moving_[static_cast<std::size_t>(m)])];
        if (Access::ranged(*s.p) && (s.window > 0 || Access::end(*s.p) != s.goal || !Access::flat(*s.p))) return false;
    }
    return true;
}

void Knobs::aim(Slot& s, double hostValue) {
    Access::goal(*s.p) = hostValue;
    s.goal = toPlain(*s.info, hostValue);
}

void Knobs::touch(int i) {
    Slot& s = slots_[static_cast<std::size_t>(i)];
    if (s.moving) return;
    s.moving = true;
    moving_[static_cast<std::size_t>(movingCount_++)] = i;
}

void Knobs::settle(const double* hostValues) {
    for (std::size_t i = 0; i < slots_.size(); ++i) {
        aim(slots_[i], hostValues[i]);
        jumpSlot(slots_[i]);
    }
    tellAll(true);
}

void Knobs::move(const Change* changes, int count) {
    for (int k = 0; k < count; ++k) {
        const Change& c = changes[k];
        Slot& s = slots_[static_cast<std::size_t>(c.knob)];
        if (c.goal != Access::goal(*s.p)) aim(s, c.goal);
        s.moved = c.moved;
        s.length = c.length;
        if (c.jump) jumpSlot(s);
        touch(c.knob);
    }
    int kept = 0;
    for (int m = 0; m < movingCount_; ++m) {
        const int i = moving_[static_cast<std::size_t>(m)];
        Slot& s = slots_[static_cast<std::size_t>(i)];
        if (step(s)) moving_[static_cast<std::size_t>(kept++)] = i;
        else s.moving = false;
    }
    movingCount_ = kept;
}

// 目標に向けて 1 格子ぶん進め、格子の終わりでの値を返す。
// 線で送られてきた動きには、そのまま付いていく（遅れは 1 格子）。急に変わったら、平均でつなぐ
double Knobs::approach(Slot& s, double goal) {
    const double move = goal - s.last;
    double steady = 0.0;  // 線として届いた分。全範囲を width 格子で動くより速い線は、急な変化とみなす
    if (s.length > kGrid / 2 && s.moved * move > 0.0) steady = std::min(std::fabs(s.moved) / s.length * kGrid, 1.0 / s.width);
    const bool sudden = std::fabs(move) > steady + kTiny;
    const double x = s.span > 1 && (sudden || s.window > 0) ? average(s, goal, sudden) : goal;
    s.last = goal;
    return x;
}

// 急に変わったあとは、過ぎた width 格子の目標の平均にする。1 回だけの変化なら、width 格子で着く直線になる。
// 急な変化が span 格子のあいだ来なければ、平均する長さを 1 格子ずつ縮めて、線に付いていく動きに戻る。
// 整数で足し引きするので、3 * span 格子より前のことは、今の値に少しも残らない（記憶が、これを当てにしている）
double Knobs::average(Slot& s, double goal, bool sudden) {
    constexpr double kOne = 4294967295.0;
    const auto whole = [](double x) { return static_cast<std::uint32_t>(x * kOne + 0.5); };
    const auto back = [&s](int n) -> std::uint32_t& { return s.past[s.at >= n ? s.at - n : s.at - n + s.span]; };  // n 格子前
    if (sudden) {
        const std::uint32_t before = whole(Access::x(*s.p));  // 平均に入れる前の格子は、ずっと今の値だったことにする
        while (s.window < s.span) {
            back(++s.window) = before;
            s.sum += before;
        }
        s.calm = 0;
    }
    const std::uint32_t now = whole(goal);
    s.sum += now;
    s.sum -= back(s.window);
    s.past[s.at] = now;
    s.at = s.at + 1 < s.span ? s.at + 1 : 0;
    if (!sudden && ++s.calm >= s.span) s.sum -= back(s.window--);
    s.still = goal == s.last ? s.still + 1 : 0;
    if (s.still + 1 < s.window) {
        if (s.window < s.span) return static_cast<double>(s.sum) / (kOne * s.window);
        return (static_cast<double>(s.sum) - (s.span - s.width) * back(s.span)) / (kOne * s.width);  // いちばん古い格子は、端数だけ入れる
    }
    s.window = 0;  // 平均する全部が、今の目標になった
    s.sum = 0;
    return goal;
}

// 1 つ進める。次の格子でも見る必要があれば true
bool Knobs::step(Slot& s) {
    ParamBase& p = *s.p;
    const ParamInfo& info = *s.info;
    const double goal = Access::goal(p);
    bool& changed = Access::changed(p);
    changed = s.fresh;
    s.fresh = false;

    if (!Access::ranged(p)) {
        const int index = static_cast<int>(goal);
        changed = changed || index != Access::index(p);
        Access::x(p) = Access::plain(p) = goal;
        Access::index(p) = index;
        return changed;
    }

    double& x = Access::x(p);
    double from = Access::end(p);
    if (s.window > 0 || s.last != goal) x = approach(s, goal);
    s.length = 0.0;
    const double to = x == goal ? s.goal : toPlain(info, x), plain = s.goal;
    if (s.span == 0) from = to;
    changed = changed || static_cast<float>(from) != Access::now(p) || plain != Access::plain(p);
    Access::plain(p) = plain;
    Access::line(p, from, to);
    Access::end(p) = to;
    Access::offset(p) = 0;
    if (Access::leveled(p)) {
        const double gain = from == to && !changed ? s.gainEnd : plainToGain(info, to);
        Access::gainLine(p, s.span == 0 ? gain : s.gainEnd, gain);
        s.gainEnd = gain;
    }
    return changed || s.window > 0 || from != to;
}

void Knobs::jumpSlot(Slot& s) {
    ParamBase& p = *s.p;
    const double goal = Access::goal(p), plain = s.goal;
    Access::x(p) = s.last = goal;
    s.length = 0.0;
    s.window = 0;
    s.sum = 0;
    Access::plain(p) = Access::end(p) = plain;
    Access::index(p) = static_cast<int>(goal);
    if (Access::ranged(p)) Access::line(p, plain, plain);
    if (Access::leveled(p)) {
        s.gainEnd = plainToGain(*s.info, plain);
        Access::gainLine(p, s.gainEnd, s.gainEnd);
    }
    Access::offset(p) = 0;
    s.fresh = true;
}

void Knobs::tellAll(bool atNext) {
    for (int i = 0; i < size(); ++i) {
        Slot& s = slots_[static_cast<std::size_t>(i)];
        s.fresh = atNext;
        Access::changed(*s.p) = true;
        touch(i);
    }
}

}  // namespace volund::detail
