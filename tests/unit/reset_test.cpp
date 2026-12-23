// reset() と入れ直し：前の音が残らず、新しく作ったときとビット単位で同じ音になる
#include "lab.hpp"

using namespace lab;

namespace {

constexpr std::initializer_list<std::uint32_t> kAll = {kBypass, kMix, kOutput, kAuto, kDelta, kGain, kLevel, kMode};

template <class Fx, class Again>
void likeNew(Again again) {
    use<Fx>();
    for (unsigned seed = 1; seed <= 8; ++seed) {
        Rig used;
        used.run(bursts(30011, 3000, 2000, seed), knobs(30011, 200, kAll, seed), -static_cast<int>(seed));  // 格子の途中で終わる
        again(used);
        Rig fresh(used.settings());
        const Audio in = noise(10000, 0.5, seed);
        CAPTURE(seed);
        CHECK(used.latency() == fresh.latency());
        CHECK(differsAt(used.run(in), fresh.run(in)) == -1);
    }
}

// 借りた場所を、使い終わりに埋めておく
struct Borrower : Hum {
    struct alignas(64) Wide {
        char x[64];
    };
    static inline int dirty = 0, crooked = 0;
    void prepare(const Setup& s) override {
        for (std::size_t n : {1, 3, 100000}) {
            char *bytes = s.buffer<char>(n), *wide = s.buffer<Wide>(n)->x;
            crooked += reinterpret_cast<std::uintptr_t>(wide) % alignof(Wide) != 0;
            dirty += std::count(bytes, bytes + n, 0) != static_cast<long>(n) || std::count(wide, wide + n * sizeof(Wide), 0) != static_cast<long>(n * sizeof(Wide));
            std::fill_n(bytes, n, 'x');
            std::fill_n(wide, n * sizeof(Wide), 'x');
        }
    }
};

template <class Fx>
void leavesNothing() {
    use<Fx>();
    Rig rig;
    rig.run(noise(5001));
    rig.reset();
    CHECK(differsAt(rig.run(Audio(5000)), Audio(5000)) == -1);
}

// 借りられないほど大きな置き場を頼む
struct Greedy : Hum {
    static inline std::size_t count = 1;
    void prepare(const Setup& s) override { s.buffer<double>(count); }
};

}  // namespace

TEST_CASE("reset：前の音が残らない") {
    leavesNothing<Late>();
    leavesNothing<Echo>();
}

TEST_CASE("reset：そのあとの音は、新しく作ったときとビット単位で同じ") {
    const auto reset = [](Rig& rig) { rig.reset(); };
    likeNew<Gain>(reset);
    likeNew<Late>(reset);
    likeNew<Echo>(reset);
    likeNew<Hum>(reset);
    likeNew<Scope>(reset);
}

TEST_CASE("入れ直し：違うレートで使ったあとも、新しく作ったときとビット単位で同じ") {
    const auto again = [](Rig& rig) {
        rig.stop();
        rig.start(96000.0);
        rig.run(noise(3001), {{100, kSize, 1}});
        rig.stop();
        rig.start(48000.0);
    };
    likeNew<Gain>(again);
    likeNew<Late>(again);
    likeNew<Echo>(again);
}

TEST_CASE("入れ直し：ありえないレートは断り、そのあとは普通に使える") {
    use<Echo>();
    Rig rig;
    rig.run(noise(1001));
    rig.stop();
    for (double rate : {0.0, -48000.0, 1e300, kEndless, std::nan("")}) {
        CAPTURE(rate);
        CHECK_FALSE(rig.start(rate));
    }
    REQUIRE(rig.start(48000.0));
    const Audio in = noise(5000);
    CHECK(differsAt(rig.run(in), Rig().run(in)) == -1);
}

TEST_CASE("置き場：buffer() は、どの型にも合う場所で、prepare() のたびに 0 で始まる") {
    use<Borrower>();
    Rig rig;
    for (int k = 0; k < 5; ++k) {
        rig.stop();
        rig.start(48000.0);
    }
    CHECK(Borrower::dirty == 0);
    CHECK(Borrower::crooked == 0);
}

TEST_CASE("置き場：借りられない大きさなら、始めるのを断って理由を残す。直れば普通に使える") {
    use<Greedy>();
    Rig rig;
    rig.stop();
    std::vector<std::size_t> sizes{SIZE_MAX / 8 + 2};         // 掛け算があふれる
    if (kCountsMemory) sizes.push_back(SIZE_MAX / 16);  // あふれないが、大きすぎる（サニタイザーは、頼んだだけで止まる）
    for (std::size_t n : sizes) {
        Greedy::count = n;
        CAPTURE(n);
        CHECK_FALSE(rig.start(48000.0));
        CHECK(rig.callbacks == 1);
        rig.plugin->on_main_thread(rig.plugin);
        CHECK(rig.log.find("音を始められなかった") != std::string::npos);
        rig.callbacks = 0;
        rig.log.clear();
    }
    Greedy::count = 1;
    REQUIRE(rig.start(48000.0));
    CHECK(differsAt(rig.run(noise(64)), Rig().run(noise(64))) == -1);
    CHECK(rig.log == "");
}
