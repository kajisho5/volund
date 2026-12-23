// 格子とつまみ（docs/spec.md 7 章）
#include "lab.hpp"
#include "runtime/engine.hpp"

using namespace lab;

namespace {

// ブロックの切り方を変えても、全部を 1024 ずつ通したときとビット単位で同じか
template <class Fx>
void sameForAnyCut(const Audio& in, const std::vector<Event>& events, const std::vector<Event>& settings = {}, int channels = 2) {
    use<Fx>();
    const Audio whole = Rig(settings, 48000.0, channels).run(in, events, 1024);
    for (int cut : {1, 7, 32, 37, 64, 5000, -1, -2, -3}) {  // 5000 は、始めに約束した長さより長い
        const Audio other = Rig(settings, 48000.0, channels).run(in, events, cut);
        CAPTURE(cut);
        CAPTURE(worstDb(other, whole));
        CHECK(differsAt(other, whole) == -1);
    }
}

// 呼ばれ方の決まりを、自分で確かめる製品
struct Strict : Effect {
    static inline int noControl = 0, badLength = 0, movedInside = 0, shared = 0, untold = 0, told = 0;
    void reset() override { left_ = 0; }
    void control() override {
        noControl += left_ != 0;
        left_ = kGrid;
        untold += !p.gain.changed() && (p.gain.now() != gain_ || p.gain.target() != target_);
        untold += !p.mode.changed() && p.mode != mode_;
        told += p.gain.changed();
        gain_ = p.gain.now(), target_ = p.gain.target();
        mode_ = p.mode;
        level_ = p.level.now();
    }
    void process(Block& b) override {
        badLength += b.frames < 1 || b.frames > left_;
        left_ -= b.frames;
        movedInside += p.mode != mode_ || p.level[0] != level_ || p.level[b.frames - 1] != level_;
        for (int c = 0; c < b.channels; ++c) {
            shared += b.in[c] == b.out[c];
            std::copy_n(b.in[c], b.frames, b.out[c]);
        }
    }
    double tail() const override { return 0.0; }

private:
    int left_ = 0, mode_ = -1;
    float level_ = 0.0f, gain_ = 99.0f, target_ = 99.0f;
};

// 決まった格子で、自分で level を決める
struct Writer : Effect {
    static inline std::vector<std::pair<int, float>> plan;  // 何番目の格子で、いくつにするか
    void reset() override { grid_ = -1; }
    void control() override {
        ++grid_;
        for (const auto& [grid, value] : plan)
            if (grid == grid_) p.level.write(value);
    }
    void process(Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = p.level[i];
    }
    double tail() const override { return kEndless; }

private:
    int grid_ = -1;
};

// 今の size をそのまま音にする。writes なら、4 番目の格子で自分で Large に変える
struct Sizes : Effect {
    static inline bool writes = false;
    void control() override {
        if (++grid_ == 4 && writes) p.size.write(1);
    }
    void process(Block& b) override {
        for (int c = 0; c < b.channels; ++c) std::fill_n(b.out[c], b.frames, static_cast<float>(p.size.value()));
    }
    double tail() const override { return kEndless; }

private:
    int grid_ = 0;
};

// gain(i) と、[i] をゲインに直した値
struct Both : Effect {
    void process(Block& b) override {
        for (int i = 0; i < b.frames; ++i) b.out[0][i] = p.gain.gain(i), b.out[1][i] = volund::gain(p.gain[i]);
    }
    double tail() const override { return kEndless; }
};

// 曲の位置が、格子の頭の本当の位置からどれだけずれているか（サンプル数）
struct Beat : Effect {
    void reset() override { at_ = 0; }
    void control() override {
        off_ = transport().tempo > 0.0 ? static_cast<float>(transport().beat * 60.0 / transport().tempo * rate() - at_) : 0.0f;
        at_ += kGrid;
    }
    void process(Block& b) override {
        for (int c = 0; c < b.channels; ++c) std::fill_n(b.out[c], b.frames, off_);
    }
    double tail() const override { return kEndless; }

private:
    double at_ = 0;
    float off_ = 0.0f;
};

// gain の決まりだけを変えた製品の表
struct OtherGain {
    ParamInfo params[9];
    PluginInfo info = kInfo;
    explicit OtherGain(void (*change)(ParamInfo&)) {
        std::copy_n(kInfo.params, 9, params);
        change(params[kGain - 1]);
        info.params = params;
    }
};

constexpr std::initializer_list<std::uint32_t> kAllKnobs = {kBypass, kMix, kOutput, kAuto, kDelta, kGain, kLevel, kMode};

}  // namespace

TEST_CASE("格子：ブロックの切り方を変えても、ビット単位で同じ音") {
    const Audio sound = noise(20000);
    SUBCASE("つまみの変化") { sameForAnyCut<Gain>(sound, knobs(20000, 300, {kGain, kMode, kMix, kOutput, kDelta}, 1)); }
    SUBCASE("Bypass の入り切り") { sameForAnyCut<Gain>(sound, knobs(20000, 400, {kBypass, kGain}, 2), {{0, kMode, 1}}); }
    SUBCASE("遅延のある製品") { sameForAnyCut<Late>(sound, knobs(20000, 400, {kBypass, kGain, kMix, kDelta}, 3)); }
    SUBCASE("残響のある製品") { sameForAnyCut<Echo>(sound, knobs(20000, 300, {kBypass, kGain, kLevel, kMix}, 4)); }
    SUBCASE("Auto gain") { sameForAnyCut<Echo>(sound, knobs(20000, 900, {kAuto, kGain}, 5), {{0, kAuto, 1}}); }
    SUBCASE("モノラル") { sameForAnyCut<Echo>(sound, knobs(20000, 300, kAllKnobs, 6), {}, 1); }
    SUBCASE("休みと、休みからの復帰") {
        const Audio in = bursts(60000, 900, 4000, 7);
        sameForAnyCut<Gain>(in, {});
        sameForAnyCut<Late>(in, {}, {{0, kGain, 0.5}});
        sameForAnyCut<Echo>(in, {});
        sameForAnyCut<Late>(in, {}, {{0, kBypass, 1}});
    }
}

TEST_CASE("格子：休みとつまみが重なっても、切り方で音が変わらない") {
    const Audio in = bursts(60000, 900, 900, 8);
    sameForAnyCut<Gain>(in, knobs(60000, 100, {kGain, kMode, kBypass, kMix}, 9));
    sameForAnyCut<Echo>(in, knobs(60000, 100, {kGain, kLevel, kBypass}, 10));
}

TEST_CASE("格子：Auto gain が入っていても、休みからの復帰が切り方で変わらない") {
    sameForAnyCut<Echo>(bursts(60000, 3000, 4000, 11), {}, {{0, kAuto, 1}});
    sameForAnyCut<Echo>(gapped(5000, 180011, 12000), {}, {{0, kAuto, 1}});  // 大きさを測る 3 秒より長い無音のあと、格子の途中で戻る
}

TEST_CASE("格子：control() は格子の頭で 1 回、process() は格子の中だけ、値は途中で変わらない") {
    Strict::noControl = Strict::badLength = Strict::movedInside = Strict::shared = Strict::untold = 0;
    use<Strict>();
    for (int cut : {1, 7, 32, 37, 1024, -1}) Rig().run(bursts(30000, 500, 500, 12), knobs(30000, 60, kAllKnobs, 13), cut);
    CHECK(Strict::noControl == 0);
    CHECK(Strict::badLength == 0);
    CHECK(Strict::movedInside == 0);
    CHECK(Strict::shared == 0);
    CHECK(Strict::untold == 0);  // 値が変わった格子では、changed() が必ず true
    Strict::told = 0;
    Rig().run(noise(48000), {{32, kGain, 0.0}});
    CHECK(Strict::told < 500);  // 着いたあとは false（1500 格子のうち、20 ms で近づく間だけ true）
}

TEST_CASE("格子：再生中に設定を読み込んでも、値は格子の途中で変わらない") {
    use<Strict>();
    const std::string other = Rig({{0, kMode, 2}, {0, kLevel, 1.0}}).save();
    Strict::movedInside = 0;
    Rig rig;
    rig.run(noise(40));
    REQUIRE(rig.load(other));
    rig.run(noise(100));
    CHECK(Strict::movedInside == 0);
}

TEST_CASE("格子：nextHead() は、その時刻以降の最初の格子の頭") {
    Gain fx;
    Engine engine(kInfo, fx);
    std::vector<double> values(static_cast<std::size_t>(kInfo.paramCount));
    engine.prepare(48000.0, 2, false, values.data());
    int wrong = 0;
    for (std::uint32_t phase = 0; phase < kGrid; ++phase) {
        for (std::uint32_t at : {0u, 5u})
            for (std::uint32_t time = 0; time < 100; ++time) {
                std::uint32_t head = at;
                while (head < time || (phase + head - at) % kGrid != 0) ++head;
                wrong += engine.nextHead(at, time) != head;
            }
        engine.run({}, 0, 1);
    }
    CHECK(wrong == 0);
}

TEST_CASE("つまみ：その時刻以降の最初の格子で効く") {
    use<Digits>();
    for (int cut : {1, 7, 32, 64, 1024, -4})
        for (std::size_t at : {0, 1, 31, 32, 33, 63, 64, 100, 991}) {
            const Audio out = Rig().run(Audio(1100), {{at, kMode, 2}}, cut);
            const std::size_t head = (at + kGrid - 1) / kGrid * kGrid;
            const Audio expected = make(1100, [&](int c, int i) {
                const auto n = static_cast<std::size_t>(i);
                if (c == 0) return n >= head ? 2.0f : 0.0f;
                return n / kGrid == 0 || n / kGrid == head / kGrid ? 1.0f : 0.0f;  // 始まりと、変わった格子だけ changed()
            });
            CAPTURE(cut);
            CAPTURE(at);
            CHECK(differsAt(out, expected) == -1);
        }
}

TEST_CASE("つまみ：急に変わったら、決めた長さ（20 ms と 100 ms）ちょうどで着く直線でつなぐ") {
    const OtherGain slow([](ParamInfo& p) { p.smoothMs = 100.0f; });
    for (const PluginInfo* info : {&kInfo, &slow.info})
        for (double rate : {44100.0, 48000.0, 96000.0, 192000.0}) {
            use<Scope>(*info);
            const double length = rate * 0.001 * info->params[kGain - 1].smoothMs;  // サンプル
            const auto frames = static_cast<std::size_t>(length * 1.5);
            const Audio out = Rig({{0, kGain, 1.0}}, rate).run(Audio(frames), {{kGrid, kGain, 0.0}});  // +12 → −60 dB
            double worst = 0.0;
            for (std::size_t i = 0; i < frames; ++i) {
                // 格子の頭の値を結ぶ。最後の格子だけは、途中で着く分をならす
                const auto at = [&](double grid) { return 12.0 - 72.0 * std::clamp(grid * kGrid / length, 0.0, 1.0); };
                const double grid = std::floor(static_cast<double>(i) / kGrid) - 1.0, inside = static_cast<double>(i % kGrid) / kGrid;
                worst = std::max(worst, std::fabs(out.ch[0][i] - (at(grid) + (at(grid + 1.0) - at(grid)) * inside)));
            }
            CAPTURE(rate);
            CAPTURE(length);
            CHECK(worst < 1e-3);
            CHECK(out.ch[0][static_cast<std::size_t>(length) + 2 * kGrid] == -60.0f);
            CHECK(out.ch[0][static_cast<std::size_t>(length) - kGrid] > -60.0f);
        }
}

TEST_CASE("つまみ：gain(i) は、[i] をゲインに直した値") {
    use<Both>();
    const Audio out = Rig().run(Audio(48000), knobs(48000, 2000, {kGain}, 14));
    double atHead = 0.0, between = 0.0;
    for (std::size_t i = 0; i < 48000; ++i) {
        const double off = std::fabs(out.ch[0][i] / out.ch[1][i] - 1.0);
        (i % kGrid == 0 ? atHead : between) = std::max(i % kGrid == 0 ? atHead : between, off);
    }
    CHECK(atHead < 1e-5);
    CHECK(between < 0.02);  // 格子の中は、dB ではなくゲインの直線なので、少し違う
}

TEST_CASE("つまみ：読み込みと reset() のあとは、すぐ目標の値になる") {
    use<Scope>();
    const std::string low = Rig({{0, kGain, 0.0}}).save();
    Rig rig({{0, kGain, 1.0}});
    CHECK(rig.run(Audio(64)).ch[0].back() == 12.0f);
    REQUIRE(rig.load(low));
    CHECK(rig.run(Audio(64)).ch[0].front() == -60.0f);
    rig.run(Audio(64), {{0, kGain, 1.0}});
    rig.reset();
    CHECK(rig.run(Audio(64)).ch[0].front() == 12.0f);
}

TEST_CASE("つまみ：write() は次の格子から効き、ホストには、効く時刻で 1 回ずつ届く") {
    use<Writer>();
    Writer::plan = {{3, 0.25f}, {10, 0.5f}, {11, 0.75f}};
    for (int cut : {1, 7, 32, 37, 64, 1024, -5}) {
        Rig rig;
        const Audio out = rig.run(Audio(640), {{70, kMode, 1}, {330, kMode, 2}, {370, kMode, 0}}, cut);  // ほかのつまみが動くと、ブロックの途中でも届く
        CAPTURE(cut);
        CHECK(differsAt(out, make(640, [](int, int i) { return i < 4 * 32 ? 0.0f : i < 11 * 32 ? 0.25f : i < 12 * 32 ? 0.5f : 0.75f; })) == -1);
        CHECK(rig.value(kLevel) == 0.75);

        std::vector<double> values;
        std::vector<std::size_t> times;
        REQUIRE(rig.told.size() % 3 == 0);
        for (std::size_t k = 0; k < rig.told.size(); k += 3) {  // 始め・値・終わりの順
            CHECK(rig.told[k].type == CLAP_EVENT_PARAM_GESTURE_BEGIN);
            CHECK(rig.told[k + 1].type == CLAP_EVENT_PARAM_VALUE);
            CHECK(rig.told[k + 2].type == CLAP_EVENT_PARAM_GESTURE_END);
            CHECK(rig.told[k + 1].param == kLevel);
            values.push_back(rig.told[k + 1].value);
            times.push_back((rig.told[k + 1].at + kGrid - 1) / kGrid);  // その時刻以降の、最初の格子
        }
        CHECK(values == std::vector<double>{0.25, 0.5, 0.75});
        CHECK(times == std::vector<std::size_t>{4, 11, 12});  // 記録された自動化で鳴らし直しても、同じ格子で効く
        CHECK(std::is_sorted(rig.told.begin(), rig.told.end(), [](const auto& a, const auto& b) { return a.at < b.at; }));
    }

    Writer::plan.clear();
    for (int grid = 0; grid < 100; ++grid) Writer::plan.emplace_back(grid, grid / 128.0f);
    Rig rig;
    rig.run(Audio(3200), {}, 3200);
    CHECK(rig.told.size() == 3 * 99);  // 最初の 0 は、もうその値なので伝えない
    CHECK(rig.value(kLevel) == 99 / 128.0);
}

TEST_CASE("つまみ：作り直しが要るものは、作り直すまで前の設定で鳴る") {
    use<Late>();
    Rig rig;
    const Audio in = noise(4000);
    const Audio before = rig.run(in, {{100, kSize, 1}, {500, kSize, 0}, {900, kSize, 1}});
    CHECK(rig.restarts.load() == 1);
    CHECK(rig.latency() == 100);
    CHECK(rig.value(kSize) == 1.0);
    CHECK(differsAt(before, Rig().run(in)) == -1);
    rig.stop();
    rig.start(48000.0);
    CHECK(rig.latency() == 1000);
    CHECK(differsAt(rig.run(in), Rig({{0, kSize, 1}}).run(in)) == -1);
}

TEST_CASE("つまみ：再生中の読み込みでも、作り直しが要るものだけは前のまま鳴る") {
    use<Sizes>();
    Sizes::writes = false;
    const std::string large = Rig({{0, kSize, 1}, {0, kMix, 0.5}}).save();
    Rig rig;
    REQUIRE(rig.load(large));
    CHECK(rig.restarts.load() == 1);
    const Audio one = make(640, [](int, int) { return 1.0; }), half = make(640, [](int, int) { return 0.5; });
    CHECK(differsAt(rig.run(one), half) == -1);  // size は 0 のまま、Mix は 50 %
    rig.stop();
    rig.start(48000.0);
    CHECK(differsAt(rig.run(one), one) == -1);
}

TEST_CASE("つまみ：同じ設定を読み込み直しても、作り直しを頼まない") {
    const OtherGain fixed([](ParamInfo& p) { p.restart = true; });
    use<Gain>(fixed.info);
    Dice dice(15);
    int asked = 0;
    for (int k = 0; k < 200; ++k) {
        Rig rig({{0, kGain, dice.unit()}});
        REQUIRE(rig.load(rig.save()));
        asked += rig.restarts;
    }
    CHECK(asked == 0);
}

TEST_CASE("つまみ：作り直しの要るものを製品が write() で変えたときも、作り直すまで前の設定で鳴る") {
    use<Sizes>();
    Sizes::writes = true;
    Rig rig;
    CHECK(differsAt(rig.run(Audio(640)), Audio(640)) == -1);
    CHECK(rig.restarts.load() == 1);
    CHECK(rig.value(kSize) == 1.0);
    rig.stop();
    rig.start(48000.0);
    CHECK(differsAt(rig.run(Audio(640)), make(640, [](int, int) { return 1.0f; })) == -1);
}

TEST_CASE("曲の位置：transport() は、どこで切っても格子の頭での値") {
    use<Beat>();
    const auto offDb = [](int cut, std::uint32_t tempoAt) {
        Rig rig;
        rig.tempo = 120.0;
        rig.tempoAt = tempoAt;
        return worstDb(rig.run(Audio(4410), {}, cut), Audio(4410));
    };
    for (int cut : {1, 7, 32, 37, 64, 441, -6}) {
        CAPTURE(cut);
        CHECK(offDb(cut, 0) < -60.0);  // 0.001 サンプル未満
    }
    for (std::uint32_t tempoAt : {1, 31, 32, 50}) {
        CAPTURE(tempoAt);
        CHECK(offDb(441, tempoAt) < -60.0);
    }
}

TEST_CASE("曲の位置：ホストが変な値を渡しても、製品には届かない") {
    struct Listener : Key {
        double tail() const override { return kEndless; }
    } fx;
    Engine engine(kInfo, fx);
    const std::vector<double> values(static_cast<std::size_t>(kInfo.paramCount));
    engine.prepare(48000.0, 2, false, values.data());
    for (double odd : {std::nan(""), kEndless, -kEndless, 0.0, -120.0, 1e9}) {
        Key::heard = {};
        engine.place({{true, odd, odd, odd, 0, 65}, 0, false});
        engine.run({}, 0, kGrid);
        CAPTURE(odd);
        CHECK(Key::heard.playing);
        CHECK(Key::heard.tempo == 0.0);
        CHECK(std::isfinite(Key::heard.beat));
        CHECK(std::isfinite(Key::heard.bar));
        CHECK(Key::heard.numerator == 4);
        CHECK(Key::heard.denominator == 4);
    }
}
