// 共通の枠（docs/spec.md 8 章）と、壊れた値の扱い（7.1）
#include "lab.hpp"
#include "runtime/frame.hpp"

using namespace lab;

namespace {

double largestStep(const Audio& a) {
    double worst = 0.0;
    for (const auto& ch : a.ch)
        for (std::size_t i = 1; i < ch.size(); ++i) worst = std::max(worst, std::fabs(static_cast<double>(ch[i]) - ch[i - 1]));
    return worst;
}
constexpr double gainAt(double db) { return (db + 60.0) / 72.0; }  // kGain のホスト値

// 40 dB 大きくする
struct Loud : Effect {
    void process(Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] * 100.0f;
    }
};

// mode が B の間だけ、壊れた値を出す。壊れた値は中にも残る
struct Broken : Effect {
    void reset() override { sum_ = 0.0f; }
    void process(Block& b) override {
        for (int i = 0; i < b.frames; ++i) {
            if (p.mode == 1) sum_ += std::numeric_limits<float>::quiet_NaN();
            if (p.mode == 2) sum_ += std::numeric_limits<float>::infinity();
            for (int c = 0; c < b.channels; ++c) b.out[c][i] = b.in[c][i] + sum_;
        }
    }

private:
    float sum_ = 0.0f;
};

}  // namespace

TEST_CASE("枠：Mix 0 % と Bypass は、遅延をそろえた原音とビット単位で同じ") {
    const Audio in = noise(8000);
    use<Gain>();
    CHECK(differsAt(Rig({{0, kBypass, 1}, {0, kMode, 1}, {0, kMix, 0.5}, {0, kOutput, 0.9}, {0, kAuto, 1}, {0, kDelta, 1}}).run(in), in) == -1);
    for (const Event& dry : {Event{0, kMix, 0}, Event{0, kBypass, 1}}) {
        CAPTURE(dry.param);
        use<Gain>();
        CHECK(differsAt(Rig({dry, {0, kMode, 2}, {0, kAuto, 1}}).run(in), in) == -1);
        use<Echo>();
        CHECK(differsAt(Rig({dry}).run(in), in) == -1);
        use<Late>();
        for (double size : {0.0, 1.0}) {
            Rig rig({dry, {0, kSize, size}});
            CHECK(rig.latency() == (size == 0.0 ? 100 : 1000));
            CHECK(differsAt(rig.run(in), late(in, rig.latency())) == -1);
        }
    }
}

TEST_CASE("枠：Bypass は 10 ms かけて直線で切り替わり、遅延は変わらない") {
    use<Gain>();
    const Audio one = make(4000, [](int, int) { return 1.0; });
    const Audio out = Rig({{0, kMode, 1}}).run(one, {{1000, kBypass, 1}, {2900, kBypass, 0}});  // −1 と 1 のあいだ
    CHECK(worstDb(out, make(4000, [](int, int i) {
        const double on = std::clamp((i - 1024) / 480.0, 0.0, 1.0), off = std::clamp((i - 2912) / 480.0, 0.0, 1.0);
        return -1.0 + 2.0 * (on - off);
    })) < -100.0);

    use<Late>();
    Rig rig;
    rig.run(noise(4000), {{1000, kBypass, 1}});
    CHECK(rig.latency() == 100);
}

TEST_CASE("枠：Bypass を何度切り替えても、音が跳ばない") {
    const Audio in = make(96000, [](int c, int i) { return 0.5 * std::sin(6.283185307 * (c + 1) * 50.0 * i / 48000.0); });
    std::vector<Event> toggles = knobs(96000, 700, {kBypass}, 31);
    for (std::size_t k = 0; k < toggles.size(); ++k) toggles[k].value = k % 2 == 0;  // 切り替えの途中でも、また切り替える
    const double sine = 0.5 * 6.283185307 * 100.0 / 48000.0;
    use<Gain>();
    CHECK(largestStep(Rig({{0, kMode, 1}}).run(in, toggles)) < 1.05 * (sine + 1.0 / 480.0));  // 上下が逆の音へ 10 ms で移る
    use<Late>();
    CHECK(largestStep(Rig({{0, kGain, 0.0}}).run(in, toggles)) < 1.05 * (sine + 0.5 / 480.0));  // ほとんど無音へ移る
}

TEST_CASE("枠：遅延のある製品で Bypass から戻るとき、中身がそろうまで原音が出る") {
    use<Late>();
    std::vector<Event> toggles = knobs(60000, 900, {kBypass}, 32);
    for (std::size_t k = 0; k < toggles.size(); ++k) toggles[k].value = k % 2 == 0;
    const Audio in = noise(60000);
    for (double size : {0.0, 1.0}) {
        // 0 dB なら、製品の音も原音も同じ。どこか 1 つでも中身が欠けていれば、差が出る
        Rig rig({{0, kGain, gainAt(0)}, {0, kSize, size}});
        CHECK(worstDb(rig.run(in, toggles), late(in, rig.latency())) < -120.0);
    }

    // 戻りきったあとは、一度も切り替えなかったときと同じ
    const std::vector<Event> settings = {{0, kGain, gainAt(-6)}};
    const Audio out = Rig(settings).run(in, {{1000, kBypass, 1}, {30000, kBypass, 0}});
    CHECK(differsAt(out, Rig(settings).run(in), 30000 + 100 + 480 + 3 * kGrid) == -1);
}

TEST_CASE("枠：Bypass から戻ったとき、入れる前の音が出てこない") {
    use<Echo>(kSideInfo);
    Audio in = noise(8000);
    const Audio key = in;
    for (auto& ch : in.ch) std::fill(ch.begin() + 2000, ch.end(), 0.0f);
    Rig rig;
    rig.side = &key;  // 休ませない
    CHECK(worstDb(rig.run(in, {{2000, kBypass, 1}, {4000, kBypass, 0}}), Audio(8000), 4000) < -120.0);
}

TEST_CASE("枠：Mix と Output の計算") {
    use<Gain>();
    const Audio in = noise(4000);
    const std::vector<Event> settings = {{0, kMode, 1}, {0, kMix, 0.25}, {0, kOutput, 0.625}};  // 25 %、+6 dB
    const Audio expected = make(4000, [&](int c, int i) {
        const double dry = in.ch[c][static_cast<std::size_t>(i)];
        return std::pow(10.0, 6.0 / 20.0) * (dry + 0.25 * (-dry - dry));
    });
    CHECK(worstDb(Rig(settings).run(in), expected) < -120.0);
}

TEST_CASE("枠：Mix・Output・Delta を動かしても、音が跳ばない") {
    use<Gain>();
    const Audio one = make(20000, [](int, int) { return 1.0; });
    const struct {
        std::uint32_t knob;
        double from, to;
    } moves[] = {{kMix, 1, 0}, {kMix, 0, 1}, {kOutput, 0.5, 0}, {kOutput, 0.5, 1}, {kDelta, 0, 1}, {kDelta, 1, 0}};
    for (const auto& m : moves) {
        CAPTURE(m.knob);
        CAPTURE(m.to);
        const Audio out = Rig({{0, kMode, 1}, {0, m.knob, m.from}}).run(one, {{5000, m.knob, m.to}});
        CHECK(largestStep(out) < 0.01 * std::max(1.0, std::fabs(static_cast<double>(out.ch[0].back()))));  // Output は +24 dB まで上がる
    }
}

TEST_CASE("枠：Delta は、製品が変えた分だけを出す") {
    const Audio in = noise(8000);
    use<Gain>();
    const Audio half = make(8000, [&](int c, int i) { return -0.5f * in.ch[c][static_cast<std::size_t>(i)]; });
    CHECK(worstDb(Rig({{0, kDelta, 1}, {0, kMode, 2}}).run(in), half) < -120.0);
    use<Late>();
    CHECK(worstDb(Rig({{0, kDelta, 1}}).run(in), Audio(8000)) < -120.0);
}

TEST_CASE("枠：順番は Output → Delta（仕様 8.1）") {
    use<Gain>();
    const Audio in = noise(8000);
    const double up = std::pow(10.0, 6.0 / 20.0);
    const Audio expected = make(8000, [&](int c, int i) { return (up - 1.0) * in.ch[c][static_cast<std::size_t>(i)]; });
    CHECK(worstDb(Rig({{0, kDelta, 1}, {0, kOutput, 0.625}}).run(in), expected) < -120.0);
}

TEST_CASE("枠：Auto gain は、±18 dB の中で同じ大きさに近づける") {
    const std::size_t second = 48000;
    const Audio in = noise(12 * second, 0.05);
    const auto change = [&](const std::vector<Event>& settings, double from, double to) {
        std::vector<Event> all = settings;
        all.push_back({0, kAuto, 1});
        const auto a = static_cast<std::size_t>(from * 48000), b = static_cast<std::size_t>(to * 48000);
        return levelDb(Rig(all).run(in), a, b) - levelDb(in, a, b);
    };
    use<Gain>();
    CHECK(change({{0, kGain, gainAt(-12)}}, 11, 12) == doctest::Approx(0.0).epsilon(0.2).scale(1));
    CHECK(change({{0, kGain, gainAt(12)}}, 11, 12) == doctest::Approx(0.0).epsilon(0.2).scale(1));
    CHECK(change({{0, kGain, gainAt(-12)}}, 1.95, 2.05) == doctest::Approx(-12.0 * std::exp(-1.0)).epsilon(0.3).scale(1));  // 時定数 2 秒
    CHECK(change({{0, kGain, gainAt(-40)}}, 11, 12) == doctest::Approx(-22.0).epsilon(0.2).scale(1));                        // 上げるのは 18 dB まで
    use<Loud>();
    CHECK(change({}, 11, 12) == doctest::Approx(22.0).epsilon(0.2).scale(1));  // 下げるのも 18 dB まで
}

TEST_CASE("枠：Auto gain は、受け付けたどのレートでも、音を壊さない") {
    use<Gain>();
    const Audio in = noise(50000);
    for (double rate : {1000.0, 2000.0, 8000.0, 22050.0, 384000.0}) {
        Rig rig({{0, kAuto, 1}, {0, kGain, gainAt(0)}});
        rig.stop();
        if (!rig.start(rate)) continue;
        CAPTURE(rate);
        CHECK(worstDb(rig.run(in), in) < -60.0);  // 0 dB なので、Auto gain も 0 dB のまま
        CHECK(rig.callbacks.load() == 0);
    }
}

TEST_CASE("枠：Auto gain は、−60 LUFS 以下では動かない") {
    use<Gain>();
    const Audio faint = noise(5 * 48000, 0.0005);  // 約 −70 LUFS
    CHECK(differsAt(Rig({{0, kAuto, 1}, {0, kGain, 0.5}}).run(faint), Rig({{0, kGain, 0.5}}).run(faint)) == -1);
}

TEST_CASE("枠：音の大きさは、BS.1770 の表（48 kHz の係数）と合う") {
    const struct {
        double hz, lufs;
    } known[] = {{38.135, -9.67}, {997, -3.01}, {10000, 0.34}};  // 片側だけの 0 dBFS のサイン波を、表の係数で計算した値
    for (const auto& k : known)
        for (double rate : {44100.0, 48000.0, 96000.0, 192000.0}) {
            Loudness meter;
            meter.prepare(rate);
            const int block = static_cast<int>(rate / 10);
            std::vector<float> sine(static_cast<std::size_t>(block)), none(sine.size());
            const float* x[] = {sine.data(), none.data()};
            for (int n = 0; n < 60 * block; ++n) {
                sine[static_cast<std::size_t>(n % block)] = static_cast<float>(std::sin(6.283185307179586 * k.hz * n / rate));
                if (n % block < block - 1) continue;
                meter.add(x, 2, block);
                meter.closeBlock();
            }
            CAPTURE(k.hz);
            CAPTURE(rate);
            CHECK(std::fabs(meter.lufs() - k.lufs) < 0.05);
        }
}

TEST_CASE("壊れた値：入力の NaN と ∞ は 0 になる") {
    use<Echo>();
    Audio in = noise(20000), clean = in;
    Dice dice(33);
    for (int k = 0; k < 300; ++k) {
        const int c = dice.below(2), i = dice.below(20000);
        in.ch[c][static_cast<std::size_t>(i)] = k % 3 == 0 ? std::numeric_limits<float>::quiet_NaN() : k % 3 == 1 ? INFINITY : -INFINITY;
        clean.ch[c][static_cast<std::size_t>(i)] = 0.0f;
    }
    CHECK(differsAt(Rig().run(in), Rig().run(clean)) == -1);
    use<Key>(kSideInfo);
    Rig rig;
    rig.side = &in;
    CHECK(differsAt(rig.run(Audio(20000)), clean) == -1);
}

TEST_CASE("壊れた値：製品が出したら、その区切りを無音にしてやり直し、記録に残す") {
    use<Broken>();
    const Audio in = noise(3000);
    for (double mode : {1.0, 2.0}) {
        Rig rig({{0, kAuto, 1}});
        const Audio out = rig.run(in, {{640, kMode, mode}, {1280, kMode, 0}});
        CHECK(differsAt(out, make(3000, [&](int c, int i) { return i >= 640 && i < 1280 ? 0.0f : in.ch[c][static_cast<std::size_t>(i)]; })) == -1);
        CHECK(rig.callbacks > 0);
        rig.plugin->on_main_thread(rig.plugin);
        CHECK(rig.log.find("20 回") != std::string::npos);
    }
}

TEST_CASE("壊れた値：共通の枠で大きくなりすぎて ∞ になったときも、その区切りを無音にする") {
    use<Gain>();
    Rig rig({{0, kOutput, 1}});  // +24 dB
    const Audio out = rig.run(make(640, [](int, int i) { return i < 320 ? 1e38 : 0.01; }));
    CHECK(worstDb(out, make(640, [](int, int i) { return i < 320 ? 0.0 : 0.01 * std::pow(10.0, 24.0 / 20.0); })) < -120.0);
    CHECK(rig.callbacks > 0);
}
