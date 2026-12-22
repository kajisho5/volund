#include "runtime/knobs.hpp"
#include "runtime/values.hpp"
#include <algorithm>
#include <cmath>

namespace volund::detail {

namespace {
constexpr double kTiny = 1e-6;      // ホスト値の差がこれより小さければ、急な変化とはみなさない
constexpr double kSameSlope = 0.1;  // 傾きの違いがこの割合までなら、1 本の線とみなす
}  // namespace

void Knobs::add(const ParamInfo& info, ParamBase& p) {
    Slot s;
    s.info = &info;
    s.p = &p;
    s.wanted = defaultHost(info);
    Access::info(p) = &info;
    Access::goal(p) = s.wanted;
    jumpSlot(s);
    slots_.push_back(s);
    changes_.resize(slots_.size());
    moving_.resize(slots_.size());
}

void Knobs::prepare(double rate) {
    for (Slot& s : slots_) s.span = std::max(0.0, rate * static_cast<double>(s.info->smoothMs) * 0.001 / kGrid);
}

// ---- 届いた変化 -------------------------------------------------------------

Knobs::Change& Knobs::change(int i) {
    Slot& s = slots_[static_cast<std::size_t>(i)];
    if (s.change < 0) {
        s.change = changeCount_++;
        changes_[static_cast<std::size_t>(s.change)] = {i, false, s.wanted, 0.0, 0.0};
    }
    return changes_[static_cast<std::size_t>(s.change)];
}

void Knobs::set(int i, double x) {
    Slot& s = slots_[static_cast<std::size_t>(i)];
    x = tidyHost(*s.info, x);
    if (x == s.wanted) return;
    change(i).goal = s.wanted = x;
}

// 同じ傾きが続いているあいだは 1 本の線とみなし、次の格子の頭までで、いちばん長い線を覚えておく
void Knobs::along(int i, double moved, double samples) {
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

void Knobs::jump(int i, double x) {
    Slot& s = slots_[static_cast<std::size_t>(i)];
    Change& c = change(i);
    c.goal = s.wanted = tidyHost(*s.info, x);
    c.jump = true;
}

// ---- 格子の頭 ---------------------------------------------------------------

void Knobs::touch(int i) {
    Slot& s = slots_[static_cast<std::size_t>(i)];
    if (s.moving) return;
    s.moving = true;
    moving_[static_cast<std::size_t>(movingCount_++)] = i;
}

void Knobs::apply(const Change& c) {
    Slot& s = slots_[static_cast<std::size_t>(c.knob)];
    s.change = -1;
    if (c.goal != Access::goal(*s.p)) {
        Access::goal(*s.p) = c.goal;
        s.goal = toPlain(*s.info, c.goal);
    }
    s.moved = c.moved;
    s.length = c.length;
    if (c.jump) jumpSlot(s);
    touch(c.knob);
}

void Knobs::applyAll() {
    for (int c = 0; c < changeCount_; ++c) apply(changes_[static_cast<std::size_t>(c)]);
    changeCount_ = 0;
}

void Knobs::settle() {
    applyAll();
    for (Slot& s : slots_) jumpSlot(s);
    tellAll(true);
}

bool Knobs::advance() {
    applyAll();
    if (movingCount_ == 0) return false;
    int kept = 0;
    for (int m = 0; m < movingCount_; ++m) {
        const int i = moving_[static_cast<std::size_t>(m)];
        Slot& s = slots_[static_cast<std::size_t>(i)];
        if (step(s)) moving_[static_cast<std::size_t>(kept++)] = i;
        else s.moving = false;
    }
    movingCount_ = kept;
    return true;
}

// 目標に向けて 1 格子ぶん進め、格子の終わりでの値を返す。
// 線で送られてきた動きには、そのまま付いていく（遅れは 1 格子）。急に変わった分だけを、span 格子かけて直線でつなぐ
double Knobs::approach(Slot& s, double goal) {
    double jump = goal - s.last;
    s.last = goal;
    if (s.span <= 0.0) return goal;
    if (s.length > kGrid / 2 && s.moved * jump > 0.0 && s.rest * jump >= 0.0) {
        // 全範囲を span 格子で動くより速い分は、線でもなめらかにする
        const double most = std::min({std::fabs(jump), std::fabs(s.moved) / s.length * kGrid, 1.0 / s.span});
        jump -= std::copysign(most, jump);
    }
    s.length = s.moved = 0.0;
    if (std::fabs(jump) > kTiny) {
        // つないでいる途中にまた変わったら、それぞれの残り時間を大きさで平均する。何回変わっても、遅れは span の半分になる
        const double a = std::fabs(s.rest), b = std::fabs(jump);
        s.left = s.rest * jump >= 0.0 ? (a * s.left + b * s.span) / (a + b) : s.span;
        s.rest += jump;
        s.pace = s.rest / s.left;
    }
    if (s.left > 1.0) {
        s.left -= 1.0;
        s.rest -= s.pace;
    } else {
        s.left = s.rest = 0.0;
    }
    return goal - s.rest;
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
    if (x != goal || s.last != goal) x = approach(s, goal);
    s.length = 0.0;
    const double to = x == goal ? s.goal : toPlain(info, x), plain = s.goal;
    if (s.span <= 0.0) from = to;
    changed = changed || static_cast<float>(from) != Access::now(p) || plain != Access::plain(p);
    Access::plain(p) = plain;
    Access::line(p, from, to);
    Access::end(p) = to;
    Access::offset(p) = 0;
    if (Access::leveled(p)) {
        const double gain = from == to && !changed ? s.gainEnd : plainToGain(info, to);
        Access::gainLine(p, s.span <= 0.0 ? gain : s.gainEnd, gain);
        s.gainEnd = gain;
    }
    return changed || x != goal || from != to;
}

void Knobs::jumpSlot(Slot& s) {
    ParamBase& p = *s.p;
    const double goal = Access::goal(p), plain = s.goal = toPlain(*s.info, goal);
    Access::x(p) = s.last = goal;
    s.rest = s.left = s.length = 0.0;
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

void Knobs::offset(int k) {
    for (int m = 0; m < movingCount_; ++m) Access::offset(*slots_[static_cast<std::size_t>(moving_[static_cast<std::size_t>(m)])].p) = k;
}

}  // namespace volund::detail
