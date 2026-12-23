// つまみのつなぎ方（docs/spec.md 7.2）
#include "lab.hpp"
#include "runtime/knobs.hpp"

using namespace lab;

namespace {

// 0〜1 のつまみ 1 つ。48 kHz、20 ms（格子 30 個）
struct One : ParamSetOf<1> {
    volund::Range x{*this, 0};
};
constexpr ParamInfo kOne{1, "x", "X", "", "", 0, 1, 0, 0, 20.0f, Curve::Lin, true, false, nullptr, nullptr, nullptr, 0, 0};
constexpr int kSpan = 30;

struct Turner {
    explicit Turner(double start = 0.0, double rate = 48000.0) {
        inbox.add(kOne);
        knobs.add(kOne, params.x);
        this->start(start, rate);
    }
    void start(double at, double rate) {
        knobs.prepare(rate);
        inbox.jump(0, at);
        inbox.clear();
        const double goal = inbox.wanted(0);
        knobs.settle(&goal);
        next();
    }
    // 格子 1 つぶん進めて、格子の頭と終わりの値を返す
    std::pair<double, double> next() {
        knobs.advance(inbox.data(), inbox.size());
        inbox.clear();
        return {params.x[0], Access::end(params.x)};
    }
    void line(double from, double to, double samples = kGrid) {  // ホストが線で送ってきた
        inbox.along(0, to - from, samples);
        inbox.set(0, to);
    }
    One params;
    Inbox inbox;
    Knobs knobs;
};

}  // namespace

TEST_CASE("つなぎ方：線には、格子 1 つの遅れでそのまま付いていく") {
    for (double slope : {0.001, -0.001, 0.01, 1.0 / kSpan}) {
        Turner t(slope > 0 ? 0.0 : 1.0);
        double x = slope > 0 ? 0.0 : 1.0, worst = 0.0;
        for (int k = 0; k < static_cast<int>(1.0 / std::fabs(slope)) - 1; ++k) {
            t.line(x, x + slope);
            const auto [from, to] = t.next();  // 線が x まで来たときの格子。終わりに、いま指されている値に着く
            worst = std::max({worst, std::fabs(from - x), std::fabs(to - (x + slope))});
            x += slope;
        }
        CAPTURE(slope);
        CHECK(worst < 1e-6);
    }
}

TEST_CASE("つなぎ方：線でも、全範囲を 20 ms で動くより速い分はなめらかにする") {
    Turner t;
    t.line(0.0, 0.5);
    double before = 0.0, fastest = 0.0;
    for (int k = 0; k < 2 * kSpan; ++k) {
        const double now = t.next().second;
        fastest = std::max(fastest, now - before);
        before = now;
    }
    CHECK(before == 0.5);
    CHECK(fastest <= 1.0 / kSpan + 0.5 / kSpan + 1e-9);
}

TEST_CASE("つなぎ方：急な変化が続いても、遅れは平均で 20 ms の半分") {
    Turner t;
    for (int k = 1; k <= 400; ++k) {  // 1 格子ごとに、点だけが届く
        t.inbox.set(0, k * 0.002);
        t.next();
    }
    const double late = (400 * 0.002 - Access::end(t.params.x)) / 0.002;  // 格子の数
    CHECK(late > 0.4 * kSpan);
    CHECK(late < 0.6 * kSpan);
}

TEST_CASE("つなぎ方：どんな動きでも、指された値の範囲から出ず、止まれば目標にぴったり着く") {
    Dice dice(7);
    int outside = 0, missed = 0, jumped = 0;
    for (int round = 0; round < 400; ++round) {
        double low = dice.unit(), high = low, x = low;
        Turner t(x);
        double before = Access::end(t.params.x);
        for (int k = 0; k < 200; ++k) {
            const int kind = dice.below(6);
            if (kind < 3) {
                double to = kind == 0 ? dice.unit() : x + (dice.unit() - 0.5) * (kind == 1 ? 0.02 : 0.2);
                to = std::clamp(to, 0.0, 1.0);
                if (dice.below(2) == 0) t.line(x, to, 1.0 + dice.below(kGrid));
                else t.inbox.set(0, to);
                x = to;
                low = std::min(low, x), high = std::max(high, x);
            }
            const auto [from, to] = t.next();
            jumped += std::fabs(from - before) > 1e-6;  // 格子の境目で飛ばない
            outside += to < low - 1e-9 || to > high + 1e-9;
            before = to;
        }
        for (int k = 0; k < kSpan + 2; ++k) t.next();
        missed += t.params.x.now() != static_cast<float>(t.inbox.wanted(0));
    }
    CHECK(outside == 0);
    CHECK(jumped == 0);
    CHECK(missed == 0);
}

TEST_CASE("つなぎ方：20 ms の 3 倍より前の動きは、今の値に少しも影響しない") {
    Dice dice(11);
    int different = 0;
    for (int round = 0; round < 600; ++round) {
        const double start = dice.unit(), rates[] = {22050.0, 44100.0, 48000.0, 96000.0};
        const double rate = rates[dice.below(4)];
        Turner busy(0.0, rate), calm(0.0, rate);  // busy だけ、直前まで大きく動いていた
        const int span = static_cast<int>(std::ceil(rate * 0.02 / kGrid));
        CHECK(busy.knobs.reach() == 3 * span);
        for (int k = 0; k < 80; ++k) busy.inbox.set(0, dice.unit()), busy.next();
        busy.inbox.set(0, start), busy.next();
        calm.inbox.jump(0, start), calm.next();
        const int kind = dice.below(4), gap = 1 + dice.below(20);
        const double speed = std::pow(10.0, -4.0 + 3.0 * dice.unit());
        double x = start, way = 1.0;
        for (int k = 1; k <= 6 * span; ++k) {
            const double before = x;
            if (dice.below(40) == 0) way = -way;
            x = std::clamp(x + way * speed * (0.5 + dice.unit()), 0.0, 1.0);
            const bool line = kind == 2 || (kind == 3 && dice.below(2) == 0);
            for (Turner* t : {&busy, &calm}) {
                if (line) t->line(before, x);
                else if (kind != 0 || k % gap == 0) t->inbox.set(0, x);
            }
            if (busy.next() != calm.next() && k > 3 * span) ++different;
        }
    }
    CHECK(different == 0);
}

TEST_CASE("つなぎ方：動いている途中で、別のレートで始め直しても、新しく作ったときと同じに動く") {
    for (const auto& rates : {std::pair{96000.0, 48000.0}, {192000.0, 22050.0}, {48000.0, 96000.0}, {48000.0, 48000.0}})
        for (int played = 1; played <= 70; ++played) {
            const double before = rates.first, after = rates.second;
            Turner old(0.0, before), fresh(0.25, after);
            for (int k = 0; k < played; ++k) {
                old.inbox.set(0, k % 2 == 0 ? 1.0 : 0.0);
                old.next();
            }
            old.start(0.25, after);
            double worst = 0.0;
            for (int k = 0; k < 200; ++k) {
                for (Turner* t : {&old, &fresh})
                    if (k % 7 == 3) t->inbox.set(0, k % 2 == 0 ? 0.9 : 0.1);
                const auto [a, b] = old.next();
                const auto [c, d] = fresh.next();
                worst = std::max({worst, std::fabs(a - c), std::fabs(b - d)});
            }
            CAPTURE(before);
            CAPTURE(after);
            CAPTURE(played);
            CHECK(worst == 0.0);
        }
}

TEST_CASE("つなぎ方：jump() は、つながずに次の格子の頭でその値にする") {
    Turner t;
    t.inbox.set(0, 1.0);
    t.next();
    t.inbox.jump(0, 0.25);
    CHECK(t.params.x.target() == 1.0f);  // 格子の頭までは変わらない
    const auto [from, to] = t.next();
    CHECK(from == 0.25);
    CHECK(to == 0.25);
    CHECK(t.params.x.changed());
    t.next();
    CHECK_FALSE(t.params.x.changed());
}
