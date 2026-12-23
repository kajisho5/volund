// 音声スレッド：ほかのスレッドと同時に動いても壊れず、メモリを確保しない（docs/spec.md 6.5）
#include "lab.hpp"
#include <chrono>
#include <thread>

using namespace lab;

namespace {

// mode が C の間は壊れた値を出し、level を自分で動かす。ホストへの知らせを全部使う
struct Busy : Late {
    void control() override { p.level.write(p.level.target() < 0.5f ? 0.75f : 0.25f); }
    void process(Block& b) override {
        Late::process(b);
        if (p.mode == 2) b.out[0][0] = std::numeric_limits<float>::quiet_NaN();
    }
};

// mode が C なら level は 1、そうでなければ 0。どちらでもない格子を数える
struct Paired : Hum {
    static inline std::atomic<int> taken{0};  // 読み込みを受け取った回数
    static inline int mixed = 0;
    void control() override {
        taken += p.mode.changed();
        mixed += (p.mode == 2) != (p.level.now() == 1.0f);
    }
};

float tiny() {  // 1e-40。普通の計算では 0 にならない、極端に小さい数
    volatile float small = 1e-20f;
    return small * small;
}
struct Tiny : Hum {
    static inline float seen = 1.0f;
    void control() override { seen = tiny(); }
};

constexpr std::initializer_list<std::uint32_t> kKnobs = {kBypass, kMix, kOutput, kDelta, kGain, kMode, kSize};

}  // namespace

TEST_CASE("スレッド：音を処理しながら、メインスレッドで保存・読み込み・表示を続けても、音と表示が食い違わない") {
    use<Busy>();
    const std::string states[] = {Rig({{0, kGain, 0.2}, {0, kMix, 0.5}, {0, kSize, 1}}).save(), Rig({{0, kOutput, 0.2}, {0, kMode, 1}}).save()};
    Rig rig;
    std::atomic<bool> stop{false};
    std::atomic<int> rounds{0};
    std::thread audio([&] {
        const Audio in = bursts(4800, 900, 900, 71);
        for (unsigned k = 0; !stop; ++k, ++rounds) {
            rig.told.clear();
            rig.run(in, knobs(4800, 100, kKnobs, k), -static_cast<int>(k % 100) - 1);
            if (k % 8 == 0) rig.reset();
        }
    });
    for (int k = 0; k < 1000 || rounds < 20; ++k) {
        CHECK(rig.load(states[k % 2]));
        CHECK(rig.save().size() == states[0].size());
        CHECK(rig.value(kGain) >= 0.0);
        CHECK(rig.tail() >= static_cast<std::uint32_t>(rig.latency()));
        rig.plugin->on_main_thread(rig.plugin);
    }
    stop = true;
    audio.join();
    rig.plugin->on_main_thread(rig.plugin);  // 最後に起きた不具合も、受け取っておく
    CHECK(rig.callbacks > 0);
    CHECK(rig.restarts > 0);
    CHECK(rig.log != "");

    // 読み込みとつまみの変化が重なっても、表示されている値のとおりの音になる
    const Audio in = noise(96000);
    std::vector<Event> now = rig.settings();
    now[kSize - 1].value = 0;  // 作り直していないので、音は前の size のまま
    CHECK(differsAt(rig.run(in), Rig(now).run(in), 72000) == -1);
}

TEST_CASE("スレッド：続けて読み込んでも、2 つの設定が混ざった音にならない") {
    use<Paired>();
    const std::string states[] = {Rig().save(), Rig({{0, kMode, 2}, {0, kLevel, 1}}).save()};
    Rig rig;
    std::atomic<bool> stop{false};
    std::thread audio([&] {
        for (const Audio in(kGrid); !stop; rig.parts.clear()) rig.run(in);
    });
    int refused = 0;
    const auto limit = std::chrono::steady_clock::now() + std::chrono::seconds(10);  // 1 コアの PC では、なかなか重ならない
    for (int k = 0; Paired::taken < 200000 && std::chrono::steady_clock::now() < limit; ++k) refused += !rig.load(states[k % 2]);
    stop = true;
    audio.join();
    CHECK(refused == 0);
    CHECK(Paired::mixed == 0);
}

TEST_CASE("音声スレッドの間だけ、極端に小さい数が 0 になり、ホストの設定は元に戻る") {
    use<Tiny>();
    Rig().run(Audio(64));
    CHECK(Tiny::seen == 0.0f);
    CHECK(tiny() != 0.0f);
}

TEST_CASE("音声スレッドで、メモリを確保も解放もしない" * doctest::skip(!kCountsMemory)) {
    long before = memoryCalls();
    {
        const NoMemory guard;
        int* volatile seen = new int;
        delete seen;
    }
    REQUIRE(memoryCalls() == before + 2);  // 数えられている

    before = memoryCalls();
    const Audio in = bursts(96000, 3000, 3000, 72);
    for (const auto& pick : {use<Gain>, use<Late>, use<Echo>, use<Hum>, use<Busy>}) {
        pick(kSideInfo);
        for (int channels : {1, 2}) {
            Rig rig({}, 48000.0, channels);
            const std::string other = rig.save();
            rig.side = &in;
            rig.tempo = 120.0;
            for (unsigned seed = 1; seed <= 3; ++seed) {
                rig.told.clear();
                rig.run(in, knobs(96000, 100, {kBypass, kMix, kOutput, kAuto, kDelta, kGain, kLevel, kMode, kSize}, seed), -static_cast<int>(seed));
                CHECK(rig.load(other));
                rig.reset();
            }
        }
    }
    CHECK(memoryCalls() == before);
}
