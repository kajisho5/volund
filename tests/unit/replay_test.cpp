// 2 回目から計算しない（docs/spec.md 8.3）。
// いつも計算するものと、覚えた音を返すものに同じことをさせて、音を比べる
#include "lab.hpp"
#include "runtime/engine.hpp"
#include "runtime/values.hpp"
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <thread>

using namespace lab;

namespace {

constexpr double kRate = 48000.0;
std::vector<double> defaults() {  // 製品の音が、そのまま出る設定
    std::vector<double> v;
    for (int i = 0; i < kInfo.paramCount; ++i) v.push_back(kInfo.params[i].stepCount > 0 ? 0.0 : 0.5);
    v[kMix - 1] = 1.0;
    v[kOutput - 1] = toHost(kInfo.params[kOutput - 1], 0.0);
    v[kGain - 1] = toHost(kInfo.params[kGain - 1], 0.0);
    return v;
}
constexpr int kGainAt = kGain - 1, kLevelAt = kLevel - 1, kBypassAt = kBypass - 1, kModeAt = kMode - 1;

// つまみで明るさが変わる残響。Every サンプルごとに繰り返す
template <int kEvery>
struct RoomOf : Effect {
    int calls = 0;  // 製品が呼ばれた格子の数（途中で切れたものも 1 と数える）
    void prepare(const Setup& s) override {
        for (float*& line : line_) line = s.buffer<float>(kEvery);
    }
    void reset() override {
        for (float* line : line_) std::fill_n(line, kEvery, 0.0f);
        dull_[0] = dull_[1] = 0.0f;
        at_ = 0;
    }
    void control() override { bright_ = 0.4f + 0.6f * p.level.now(), back_ = p.mode == 1 ? -0.4f : 0.4f; }
    void process(Block& b) override {
        ++calls;
        for (int i = 0; i < b.frames; ++i) {
            for (int c = 0; c < b.channels; ++c) {
                const float x = b.in[c][i] * p.gain.gain(i);
                dull_[c] += bright_ * (line_[c][at_] - dull_[c]);
                line_[c][at_] = std::tanh(x + back_ * dull_[c]);
                b.out[c][i] = line_[c][at_];
            }
            at_ = (at_ + 1) % kEvery;
        }
    }
    double tail() const override { return memory(); }
    double memory() const override { return 18.0 * kEvery / rate(); }  // 1 回で 8 dB。18 回で 143 dB

protected:
    float* line_[2] = {};
    float dull_[2] = {}, bright_ = 1.0f, back_ = 0.4f;
    int at_ = 0;
};
using Room = RoomOf<83>;  // 音の記憶は約 30 ms

ReplayPlan always(int pace = 24, int reels = 0) { return {ReplayPlan::Use::Always, 0.0, pace, reels, true}; }
ReplayPlan never() { return {ReplayPlan::Use::Never}; }

// 1 台のエンジン
template <class Fx>
struct Deck {
    explicit Deck(const ReplayPlan& plan, const PluginInfo& info = kInfo) : engine(info, fx) {
        engine.plan(plan);
        engine.prepare(kRate, 2, false, defaults().data());
        clear();
    }
    void clear() {
        fx.calls = 0;
    }
    std::uint64_t spared() const { return engine.replay() != nullptr ? engine.replay()->spared() : 0; }
    Fx fx;
    Engine engine;
};

// 曲。位置から決まる音なので、何度再生しても同じになる。take を変えると、別の演奏になる
float songAt(std::int64_t at, int c, int take) {
    if (at < 0) return 0.0f;
    const double t = static_cast<double>(at) / kRate, beat = std::fmod(t, 0.25);
    const double tone = std::sin(6.2831853 * (180.0 + 40.0 * c + 25.0 * take) * t) * std::exp(-beat * 12.0);
    return static_cast<float>(0.4 * tone + 0.05 * std::sin(6.2831853 * 3000.0 * t));
}

// 同じことを 2 台にさせて、音を比べる
template <class Fx>
struct Pair {
    explicit Pair(const ReplayPlan& plan, const PluginInfo& info = kInfo) : calc(never(), info), keep(plan, info) {}

    // 曲の at から frames サンプルを、block ずつ再生する
    void play(std::int64_t at, int frames, int block, int take = 0) {
        for (int done = 0; done < frames; done += block) step(at + done, std::min(block, frames - done), take, true);
    }
    void stopped(int frames, int block = 256) {
        for (int done = 0; done < frames; done += block) step(0, std::min(block, frames - done), -1, false);
    }
    void set(int param, double value) {
        calc.engine.set(param, value);
        keep.engine.set(param, value);
        turn();
    }
    void key(int take) { key_ = take, turn(); }  // サイドチェーンに入れる演奏。−1 なら、つながない
    void tempo(double bpm) { tempo_ = bpm, turn(); }
    void turn() { note(), turned_ = true; }
    void line(int param, double from, double to, double samples) {  // ホストが線で送ってきた
        for (Engine* e : {&calc.engine, &keep.engine}) {
            e->along(param, to - from, samples);
            e->set(param, to);
        }
    }
    void note() { changed_ = total_; }  // ここで、前と違うことをした

    void step(std::int64_t at, int frames, int take, bool playing) {
        const auto n = static_cast<std::size_t>(frames);
        if (playing) {
            if (turned_ || take != take_) forks_.push_back(at);
            turned_ = false;
            take_ = take;
            for (const std::int64_t f : forks_)
                if (f >= at && f < at + frames) changed_ = std::max(changed_, total_ + static_cast<long>(f - at));
        }
        const auto part = [&](int which) { return make(n, [&](int c, int i) { return take < 0 || which < 0 ? 0.0f : songAt(at + i, c, which); }); };
        const Audio in = part(take), side = part(key_);
        Audio a(n), b(n);
        run(calc.engine, in, side, a, at, playing);
        run(keep.engine, in, side, b, at, playing);
        for (std::size_t i = 0; i < n; ++i, ++total_)
            for (int c : {0, 1}) {
                const double d = std::fabs(static_cast<double>(a.ch[c][i]) - static_cast<double>(b.ch[c][i]));
                all_ = std::max(all_, d);
                if (total_ - changed_ > kGrace && d > worst_) worst_ = d, worstAt_ = total_;
            }
        if (tape != nullptr)
            for (int c : {0, 1}) tape->ch[c].insert(tape->ch[c].end(), b.ch[c].begin(), b.ch[c].end());
    }
    void run(Engine& e, const Audio& in, const Audio& side, Audio& out, std::int64_t at, bool playing) const {
        const float* from[] = {in.ch[0].data(), in.ch[1].data()};
        const float* second[] = {side.ch[0].data(), side.ch[1].data()};
        float* to[] = {out.ch[0].data(), out.ch[1].data()};
        const auto frames = static_cast<std::uint32_t>(in.size());
        e.place({{playing, tempo_, static_cast<double>(at) / kRate * tempo_ / 60.0}, at, true});
        e.beginBlock(frames);
        e.run({from, key_ < 0 ? nullptr : second, to, 2, key_ < 0 ? 0 : 2, 2}, 0, frames);
    }
    double worstDb() const { return 20.0 * std::log10(worst_ + 1e-12); }  // 変えた直後を除いた、いちばん大きな差
    double allDb() const { return 20.0 * std::log10(all_ + 1e-12); }      // 変えた直後も含めた差

    static constexpr long kGrace = 1200;  // 25 ms：移り終わるまでの 20 ms と、残響に残る 5 ms
    Deck<Fx> calc, keep;
    Audio* tape = nullptr;
    std::vector<std::int64_t> forks_;  // 前に、入力かつまみを変えた場所。次に通るときは、前と同じに進むという見込みが外れることがある
    bool turned_ = false;
    int take_ = 0, key_ = -1;
    double tempo_ = 120.0;
    long total_ = 0, changed_ = -100000, worstAt_ = -1;
    double worst_ = 0.0, all_ = 0.0;
};

}  // namespace

TEST_CASE("記憶：同じ所を頭から 2 回再生すると、2 回目はほとんど計算せず、1 ビットも違わない") {
    Pair<Room> t(always());
    for (int pass = 0; pass < 3; ++pass) {
        CAPTURE(pass);
        t.stopped(9600);
        t.keep.clear();
        t.all_ = 0.0;
        t.play(1010, 80128, 256);
        CHECK(t.all_ == 0.0);
        t.play(1010 + 80128, 15872, 256);  // 覚えた音が終わる手前で、続きを計算できるように追いつく
        CHECK(t.allDb() < -140.0);
        if (pass > 0) CHECK(t.keep.fx.calls < 200);  // 始まりの 8 格子と、終わりに備えて追いつく分
        else CHECK(t.keep.fx.calls >= 3000);
    }
    CHECK(t.keep.spared() > 5900);
}

TEST_CASE("記憶：同じ所を繰り返すと、3 周目からは 1 度も計算しない") {
    for (const int block : {64, 100, 480, 1024}) {
        CAPTURE(block);
        for (const auto& part : {std::pair<std::int64_t, int>{48000, 48000}, {1010, 50001}, {77, 12345}}) {
            const std::int64_t from = part.first;
            const int length = part.second;
            CAPTURE(length);
            Pair<Room> t(always());
            t.play(from, length, block);
            t.note();
            t.play(from, length, block);
            t.keep.clear();
            for (int pass = 0; pass < 3; ++pass) t.play(from, length, block);
            CHECK(t.keep.fx.calls == 0);
            CHECK(t.worstDb() < -120.0);
        }
    }
}

TEST_CASE("記憶：繰り返しを抜けて、まっすぐ先へ進んでも途切れない") {
    for (const int length : {48000, 50001, 12345}) {
        CAPTURE(length);
        Pair<Room> t(always());
        for (int pass = 0; pass < 2; ++pass) t.play(1010, length, 128), t.note();
        for (int pass = 0; pass < 3; ++pass) t.play(1010, length, 128);
        t.keep.clear();
        t.play(1010, length, 128);
        CHECK(t.keep.fx.calls == 0);
        t.play(1010 + length, 20000, 128);
        CHECK(t.worstDb() < -120.0);
    }
}

TEST_CASE("記憶：覚えた音に移ってすぐに外れたら、止めておいた製品の続きを計算する") {
    // 計算し直すと 28 格子。移ってから 10 格子なら、続きを計算するほうが早く、前の音のなごりも残らない
    Pair<Room> t(always());
    t.play(0, 48000, 32);
    t.keep.clear();
    int at = 0;
    for (; t.keep.spared() < 10; at += 32) t.play(at, 32, 32);  // 覚えた音で 10 格子
    const int before = t.keep.fx.calls;
    t.note();
    t.set(kLevelAt, 0.9);
    t.play(at, 32, 32);
    CHECK(t.keep.fx.calls - before <= 11);  // 抜けていた 10 格子と、今の格子
    t.play(at + 32, 256, 32);
    t.all_ = 0.0;
    t.play(at + 288, 9600, 32);  // つなぎ（5 ms）のあとは、1 ビットも違わない
    CHECK(t.all_ == 0.0);
}

TEST_CASE("記憶：つまみを触ると 20 ms で新しい音に移り、同じ所をもう一度通ればまた覚える") {
    Pair<Room> t(always());
    for (int pass = 0; pass < 3; ++pass) t.play(0, 48000, 128);
    t.play(0, 20000, 128);
    t.set(kLevelAt, 0.9);
    t.play(20000, 28000, 128);
    CHECK(t.worstDb() < -120.0);
    CHECK(t.allDb() < 0.0);
    t.keep.clear();
    for (int pass = 0; pass < 3; ++pass) t.play(0, 48000, 128);
    CHECK(t.worstDb() < -120.0);
    CHECK(t.keep.fx.calls < 2000);
    t.keep.clear();
    t.play(0, 48000, 128);
    CHECK(t.keep.fx.calls == 0);
}

TEST_CASE("記憶：入ってくる音が変わっても、20 ms で新しい音に移る") {
    Pair<Room> t(always());
    for (int pass = 0; pass < 3; ++pass) t.play(0, 48000, 128);
    CHECK(t.keep.spared() > 1000);
    t.play(0, 20000, 128);
    t.note();
    t.play(20000, 28000, 128, 1);
    t.note();
    t.play(0, 48000, 128);
    CHECK(t.worstDb() < -120.0);
}

TEST_CASE("記憶：自動化の線が付いた所も覚える") {
    Pair<Room> t(always());
    for (int pass = 0; pass < 5; ++pass) {
        CAPTURE(pass);
        if (pass == 1) t.note();
        if (pass == 3) t.keep.clear();
        double before = 0.2;
        for (int at = 0; at < 48000; at += 480) {
            const double now = 0.2 + 0.6 * std::fabs(std::sin(at / 9000.0));
            if (at == 0) t.set(kLevelAt, now);
            else t.line(kLevelAt, before, now, 480);
            before = now;
            t.play(at, 480, 480);
        }
    }
    CHECK(t.keep.fx.calls == 0);
    CHECK(t.worstDb() < -120.0);
}

TEST_CASE("記憶：つまみが動き続けている途中で追いついても、値がずれない") {
    struct Short : Gain {  // 音の記憶がない製品
        double tail() const override { return 0.0; }
        int calls = 0;
    };
    for (const bool lines : {false, true}) {
        CAPTURE(lines);
        Pair<Short> t(always(12));
        for (int pass = 0; pass < 4; ++pass) {
            double before = 0.0;
            for (int k = 0; k < 1500; ++k) {  // 格子 1 つごとに、点か線が届く
                const double now = 0.55 + 0.4 * std::sin(k * 0.011) * std::sin(k * 0.0037 + 1.0);
                if (lines && k > 0) t.line(kGainAt, before, now, 32);
                else for (Engine* e : {&t.calc.engine, &t.keep.engine}) e->set(kGainAt, now);
                before = now;
                if (k % 400 == 200) t.note();
                t.play(k * 32, 32, 32, pass > 0 && k % 400 >= 200 ? pass : 0);  // 途中で、違う音に変わる
            }
        }
        CHECK(t.keep.spared() > 700);
        CHECK(t.worstDb() < -140.0);
    }
}

// でたらめに触る。返した格子の数を返す
template <class Fx>
long shake(unsigned seed, const PluginInfo& info = kInfo) {
    CAPTURE(seed);
    Dice dice(seed);
    Pair<Fx> t(always(12 + dice.below(40), dice.below(3) == 0 ? 6 : 0), info);
    std::int64_t at = 0;
    for (int step = 0; step < 90; ++step) {
        const int blocks[] = {32, 64, 128, 480, 37, 1024, 1 + dice.below(300)};
        const int block = blocks[dice.below(7)];
        if (info.sidechain && dice.below(4) == 0) t.key(dice.below(3) - 1);
        if (dice.below(8) == 0) t.tempo(dice.below(2) == 0 ? 120.0 : 97.0);
        switch (dice.below(12)) {
            case 0: t.set(kLevelAt, dice.unit()); break;
            case 1: t.set(kGainAt, 0.7 + 0.2 * dice.unit()); break;
            case 2: t.set(kModeAt, dice.below(2) * 0.5); break;
            case 3: t.note(), t.stopped(1 + dice.below(9000), block); t.note(); break;
            case 4: t.set(kBypassAt, 1.0), t.play(at, 3000, block), at += 3000, t.set(kBypassAt, 0.0); break;
            case 5: t.note(), at = dice.below(40000); break;
            case 6: t.note(), t.play(at, 2000 + dice.below(4000), block, 1), t.note(); break;
            default:  // 同じ所を、何度か繰り返す
                const int from = dice.below(4) * 8000 + 5, length = 8000 + dice.below(2) * 4000;
                t.note();
                for (int k = 0; k < 4; ++k) t.play(from, length, block), t.note();
                at = from + length;
                break;
        }
        const int more = 1000 + dice.below(4000);
        t.play(at, more, block);
        at += more;
    }
    CHECK_MESSAGE(t.worstDb() < -110.0, "いちばん違ったのは ", t.worstAt_, " サンプル目");
    CHECK(!t.keep.engine.replay()->misled());
    return static_cast<long>(t.keep.spared());
}

// 長さをつまみで変えるディレイ。短くしている間も、古い音を取っておく
struct Tape : Room {
    void control() override { Room::control(), every_ = p.mode == 1 ? 700 : 83; }
    void prepare(const Setup& s) override {
        for (float*& line : line_) line = s.buffer<float>(kLong);
    }
    void reset() override {
        for (float* line : line_) std::fill_n(line, kLong, 0.0f);
        at_ = 0;
    }
    void process(Block& b) override {
        ++calls;
        for (int i = 0; i < b.frames; ++i, at_ = (at_ + 1) % kLong)
            for (int c = 0; c < b.channels; ++c) {
                line_[c][at_] = b.in[c][i] * p.gain.gain(i);
                b.out[c][i] = line_[c][at_] + bright_ * line_[c][(at_ + kLong - every_) % kLong];
            }
    }
    double memory() const override { return every_ / rate(); }

private:
    static constexpr int kLong = 1000;
    int every_ = 83;
};

// 700 サンプル遅れて出てくる
struct Later : Room {
    void prepare(const Setup& s) override {
        Room::prepare(s);
        for (float*& line : wait_) line = s.buffer<float>(700);
    }
    void reset() override {
        Room::reset();
        for (float* line : wait_) std::fill_n(line, 700, 0.0f);
        next_ = 0;
    }
    int latency() const override { return 700; }
    void process(Block& b) override {
        Room::process(b);
        for (int i = 0; i < b.frames; ++i, next_ = (next_ + 1) % 700)
            for (int c = 0; c < b.channels; ++c) std::swap(b.out[c][i], wait_[c][next_]);
    }

private:
    float* wait_[2] = {};
    int next_ = 0;
};

// サイドチェーンが鳴ると、小さくなる
struct Ducked : Room {
    void reset() override { Room::reset(), key_ = 0.0f; }
    void process(Block& b) override {
        Room::process(b);
        for (int i = 0; i < b.frames; ++i) {
            const float now = b.side != nullptr ? std::fabs(b.side[0][i]) + std::fabs(b.side[1][i]) : 0.0f;
            key_ += (now > key_ ? 0.2f : 0.02f) * (now - key_);
            for (int c = 0; c < b.channels; ++c) b.out[c][i] /= 1.0f + 4.0f * key_;
        }
    }

private:
    float key_ = 0.0f;
};

// 曲の拍に合わせて揺れる
struct Swung : Room {
    void control() override { Room::control(), volume_ = transport().playing ? 0.6f + 0.4f * static_cast<float>(std::sin(6.2831853 * transport().beat)) : 1.0f; }
    void process(Block& b) override {
        Room::process(b);
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] *= volume_;
    }

private:
    float volume_ = 1.0f;
};

TEST_CASE("記憶：でたらめに触っても、いつも計算するものと同じ音になる") {
    // 長く回すときは、乱数の最初の番号を SEED、数を SEEDS で渡す
    const unsigned from = std::getenv("SEED") ? static_cast<unsigned>(std::atoi(std::getenv("SEED"))) : 1, count = std::getenv("SEEDS") ? static_cast<unsigned>(std::atoi(std::getenv("SEEDS"))) : 4;
    long room = 0, tape = 0, later = 0, ducked = 0, swung = 0;
    for (unsigned seed = from; seed < from + count; ++seed) {
        room += shake<Room>(seed), tape += shake<Tape>(seed), later += shake<Later>(seed);
        ducked += shake<Ducked>(seed, kSideInfo), swung += shake<Swung>(seed);
    }
    for (const long spared : {room, tape, later, ducked, swung}) CHECK(spared > 4000 * count);  // 覚えた音も、たくさん使われている
}

TEST_CASE("記憶：曲の位置が分からないときと、止まっているときは使わない") {
    Deck<Room> d(always());
    const Audio in = noise(4096);
    for (int pass = 0; pass < 6; ++pass) {
        Audio out(in.size());
        const float* from[] = {in.ch[0].data(), in.ch[1].data()};
        float* to[] = {out.ch[0].data(), out.ch[1].data()};
        d.engine.place({{pass % 2 == 0, 120.0}, 0, false});
        d.engine.beginBlock(4096);
        d.engine.run({from, nullptr, to, 2, 0, 2}, 0, 4096);
    }
    CHECK(d.spared() == 0);
}

// 入力と関係なく揺れる音
struct Wobble : Room {
    void process(Block& b) override {
        Room::process(b);
        for (int i = 0; i < b.frames; ++i) {
            phase_ += 0.0002;
            for (int c = 0; c < b.channels; ++c) b.out[c][i] *= static_cast<float>(1.0 + 0.3 * std::sin(phase_));
        }
    }

private:
    double phase_ = 0.0;
};

TEST_CASE("記憶：入力と設定だけでは決まらない音（揺れ、乱数）には使わない") {
    Pair<Wobble> t(always());
    for (int pass = 0; pass < 12; ++pass) t.play(0, 48000, 128);
    CHECK(t.keep.spared() == 0);
    CHECK(t.all_ == 0.0);
    CHECK(!t.keep.engine.replay()->working());
}

// 本当の記憶より短い memory() を答える
struct Liar : RoomOf<830> {
    double memory() const override { return 0.0005; }
};

TEST_CASE("記憶：memory() が短すぎる製品は、気づいたら使うのをやめる") {
    Pair<Liar> t(always());
    for (int pass = 0; pass < 4; ++pass) t.play(0, 24000, 128);
    t.play(0, 12000, 128);
    t.set(kLevelAt, 0.1);
    t.play(12000, 12000, 128);
    CHECK(t.keep.engine.replay()->misled());
    CHECK(!t.keep.engine.replay()->working());
    t.play(0, 24000, 128);
    t.worst_ = 0.0;  // 気づくまでの音は、違っていてもしかたがない
    t.play(0, 48000, 128);
    CHECK(t.worstDb() < -100.0);
}

// 曲の速さで音が変わる
struct Synced : Room {
    void control() override {
        Room::control();
        volume_ = transport().tempo > 100.0 ? 1.0f : 0.5f;
    }
    void process(Block& b) override {
        Room::process(b);
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] *= volume_;
    }

private:
    float volume_ = 1.0f;
};

TEST_CASE("記憶：曲の速さを読む製品は、速さが変わったら計算し直す") {
    Deck<Synced> d(always());
    const Audio in = make(24000, [](int c, int i) { return songAt(i, c, 0); });
    const auto pass = [&](double tempo) {
        Audio out(in.size());
        for (std::size_t at = 0; at < in.size(); at += 128) {
            const std::uint32_t frames = static_cast<std::uint32_t>(std::min<std::size_t>(128, in.size() - at));
            const float* from[] = {&in.ch[0][at], &in.ch[1][at]};
            float* to[] = {&out.ch[0][at], &out.ch[1][at]};
            d.engine.place({{true, tempo, static_cast<double>(at) / 24000.0}, static_cast<std::int64_t>(at), true});
            d.engine.beginBlock(frames);
            d.engine.run({from, nullptr, to, 2, 0, 2}, 0, frames);
        }
        return out;
    };
    for (int k = 0; k < 4; ++k) pass(120.0);
    CHECK(d.spared() > 1000);
    const Audio fast = pass(120.0), slow = pass(90.0);
    CHECK(levelDb(fast, 4800, 24000) - levelDb(slow, 4800, 24000) == doctest::Approx(6.0206).epsilon(0.001));
}

// つまみを自分で動かす
struct Writer : Room {
    void process(Block& b) override {
        Room::process(b);
        if (++count_ == 300) p.level.write(0.25);
    }

private:
    int count_ = 0;
};

TEST_CASE("記憶：つまみを自分で動かす製品には使わない") {
    Pair<Writer> t(always());
    for (int pass = 0; pass < 4; ++pass) t.play(0, 24000, 128);
    CHECK(!t.keep.engine.replay()->working());
}

// たまに壊れた値を出す
struct Broken : Room {
    void process(Block& b) override {
        Room::process(b);
        if (b.in[0][0] > 0.39f) b.out[0][0] = std::numeric_limits<float>::quiet_NaN();
    }
};

TEST_CASE("記憶：壊れた値を出す製品には使わず、いつもと同じように無音にする") {
    Pair<Broken> t(always());
    for (int pass = 0; pass < 3; ++pass) t.play(0, 24000, 128);
    CHECK(t.calc.engine.hasFaults());
    CHECK(t.keep.engine.hasFaults());
    CHECK(!t.keep.engine.replay()->working());
    CHECK(t.all_ == 0.0);
}

TEST_CASE("記憶：置き場が足りなくても音は同じで、入る分だけは使う") {
    Pair<Room> t(always(24, 5));  // 5 巻き。0.43 秒ぶん
    t.play(0, 48000, 128);
    t.note();
    t.play(0, 48000, 128);
    const auto before = t.keep.spared();
    for (int pass = 0; pass < 4; ++pass) t.play(0, 48000, 128);
    CHECK(t.worstDb() < -120.0);
    CHECK(t.keep.spared() - before > 4 * 300);
}

TEST_CASE("記憶：ブロックの切り方が違っても、覚えた音が使える") {
    Pair<Room> t(always());
    t.play(0, 48000, 128);
    t.note();
    t.play(0, 48000, 480);
    t.keep.clear();
    for (const int block : {37, 1, 1024, 333, 64}) t.play(0, 48000, block);
    CHECK(t.keep.fx.calls == 0);
    CHECK(t.worstDb() < -120.0);
}

// 1 回の計算を 40 回繰り返す、重い製品
struct Heavy : Room {
    void process(Block& b) override {
        for (int k = 0; k < 40; ++k) Room::process(b);
    }
};

TEST_CASE("記憶：軽い製品では使わず、重い製品では使う。書き出し中は使わない") {
    struct Light : Gain {
        int calls = 0;
    };
    const auto cost = [](auto probe) { return probe.engine.weigh(Replay::kWorth); };
    ReplayPlan plan;
    plan.cost = cost(Deck<Light>(never()));
    if (kCountsMemory) CHECK(plan.cost < Replay::kWorth);  // サニタイザーつきでは、どの製品も何倍も遅い
    plan.cost = std::min(plan.cost, Replay::kWorth * 0.99);
    CHECK(Deck<Light>(plan).engine.replay() == nullptr);
    plan.cost = cost(Deck<Heavy>(never()));
    CHECK(plan.cost > Replay::kWorth);
    Deck<Heavy> heavy(plan);
    CHECK(heavy.engine.replay() != nullptr);
    heavy.engine.prepare(kRate, 2, true, defaults().data());
    CHECK(heavy.engine.replay() == nullptr);

    PluginInfo off = kInfo;  // audio.replay = false
    off.replay = false;
    CHECK(Deck<Heavy>(always(), off).engine.replay() == nullptr);
}

TEST_CASE("記憶：重さは、サイドチェーンをつないで量る") {
    struct Keyed : Gain {
        void process(Block& b) override {
            missing = missing || b.side == nullptr;
            Gain::process(b);
        }
        bool missing = false;
        int calls = 0;
    };
    for (const PluginInfo* info : {&kInfo, &kSideInfo}) {
        Deck<Keyed> d(never(), *info);
        d.engine.weigh(Replay::kWorth);
        CHECK(d.fx.missing == !info->sidechain);
    }
}

TEST_CASE("記憶：音声スレッドではメモリを確保しない" * doctest::skip(!kCountsMemory)) {
    ReplayPlan plan;
    plan.use = ReplayPlan::Use::Always;
    Deck<Room> d(plan);
    const Audio in = make(24000, [](int c, int i) { return songAt(i, c, 0); });
    Audio out(in.size());
    const long before = memoryCalls();
    for (int pass = 0; pass < 12 && d.spared() < 2000; ++pass) {
        std::this_thread::sleep_for(std::chrono::milliseconds(60));  // 倉庫番が置き場を用意する
        const NoMemory watch;
        for (std::size_t at = 0; at < in.size(); at += 128) {
            const std::uint32_t frames = static_cast<std::uint32_t>(std::min<std::size_t>(128, in.size() - at));
            const float* from[] = {&in.ch[0][at], &in.ch[1][at]};
            float* to[] = {&out.ch[0][at], &out.ch[1][at]};
            d.engine.place({{true, 120.0}, static_cast<std::int64_t>(at), true});
            d.engine.beginBlock(frames);
            d.engine.run({from, nullptr, to, 2, 0, 2}, 0, frames);
        }
    }
    CHECK(memoryCalls() == before);
    CHECK(d.spared() >= 2000);
}
