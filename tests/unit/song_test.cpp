// 曲の位置と格子（docs/spec.md 7.1）
#include "lab.hpp"
#include "runtime/engine.hpp"

using namespace lab;

namespace {

// 格子の頭（control）が、曲のどのサンプルで来たかを書き留める製品
struct Heads : Effect {
    static inline std::vector<int> pieces;  // 0 は格子の頭。ほかは process() の長さ
    static inline double beat = 0.0;
    void control() override { pieces.push_back(0), beat = transport().beat; }
    void process(Block& b) override { pieces.push_back(b.frames); }
    double tail() const override { return kEndless; }
};

struct Song {
    Song() {
        const std::vector<double> values = [] {
            std::vector<double> v;
            for (int i = 0; i < kInfo.paramCount; ++i) v.push_back(kInfo.params[i].stepCount > 0 ? 0.0 : 0.5);
            return v;
        }();
        engine.prepare(48000.0, 2, false, values.data());
        Heads::pieces.clear();
    }
    void play(std::int64_t sample, std::uint32_t frames) {
        engine.place({{true, 120.0}, sample, true});
        engine.run({}, 0, frames);
    }
    void stopped(std::uint32_t frames) {
        engine.place({{false, 120.0}, 1000, true});
        engine.run({}, 0, frames);
    }
    // from から数えて、格子の頭が来たサンプル
    std::vector<std::int64_t> heads(std::int64_t from) {
        std::vector<std::int64_t> at;
        for (int x : Heads::pieces) x == 0 ? at.push_back(from) : static_cast<void>(from += x);
        Heads::pieces.clear();
        return at;
    }
    Heads fx;
    Engine engine{kInfo, fx};
};
using At = std::vector<std::int64_t>;

}  // namespace

TEST_CASE("曲の位置：再生している間、格子は曲の頭から数える") {
    for (std::uint32_t block : {1u, 7u, 31u, 32u, 33u, 64u, 100u, 480u}) {
        Song song;
        CAPTURE(block);
        std::int64_t at = 1010;  // 32 で割り切れない所から
        for (; at < 3000; at += block) song.play(at, block);
        const At heads = song.heads(1010);
        CHECK(heads[0] == 1010);  // 始めた所で 1 回
        for (std::size_t i = 1; i < heads.size(); ++i) REQUIRE(heads[i] == 1024 + 32 * static_cast<std::int64_t>(i - 1));
        CHECK(heads.size() == 1u + static_cast<std::size_t>((at - 1024 + 31) / 32));
    }
}

TEST_CASE("曲の位置：曲の頭より前（負の位置）でも同じ") {
    Song song;
    song.play(-100, 200);
    CHECK(song.heads(-100) == At{-100, -96, -64, -32, 0, 32, 64, 96});
}

TEST_CASE("曲の位置：飛んだら、そこで新しい格子を始める") {
    Song song;
    song.play(0, 40);
    song.play(500, 60);
    song.play(560, 40);
    CHECK(song.heads(0) == At{0, 32, 40, 40 + 12, 40 + 44, 40 + 76});  // 500、512、544、576
}

TEST_CASE("曲の位置：格子の頭ちょうどへ飛んだときは、頭が 2 回来ない") {
    Song song;
    song.play(0, 32);
    song.play(32, 32);
    song.play(3200, 32);  // 格子の終わりから
    song.play(3232, 40);
    song.play(96, 32);    // 格子の途中から
    CHECK(song.heads(0) == At{0, 32, 64, 96, 128, 136});
}

TEST_CASE("曲の位置：ホストの小さなずれでは、格子を切り直さない") {
    Song song;
    for (int k = 0; k < 50; ++k) song.play(k * 100 + k % 3 - 1, 100);
    const At heads = song.heads(-1);
    for (std::size_t i = 2; i < heads.size(); ++i) REQUIRE(heads[i] - heads[i - 1] == 32);
}

TEST_CASE("曲の位置：止まっている間と、位置を教えないホストでは、自由に数える") {
    Song song;
    for (int k = 0; k < 10; ++k) song.stopped(50);
    At heads = song.heads(0);
    for (std::size_t i = 0; i < heads.size(); ++i) REQUIRE(heads[i] == static_cast<std::int64_t>(i) * 32);

    song.engine.place({{true, 120.0}, 5, false});
    song.engine.run({}, 0, 64);
    CHECK(song.heads(500) == At{512, 544});
}

TEST_CASE("曲の位置：でたらめな位置を続けて渡されたら、信用せずに数え続ける") {
    Song song;
    Dice dice(3);
    for (int k = 0; k < 200; ++k) song.play(dice.below(1 << 30), 50);
    const At heads = song.heads(0);
    int wrong = 0;
    for (std::size_t i = 8; i < heads.size(); ++i) wrong += heads[i] - heads[i - 1] != 32;
    CHECK(wrong == 0);

    // 普通に進むようになったら、また曲の頭から数える
    std::int64_t at = 4000;
    for (int k = 0; k < 4; ++k, at += 50) song.play(at, 50);
    Heads::pieces.clear();
    song.play(at, 100);
    for (std::int64_t head : song.heads(at)) CHECK(head % 32 == 0);
}

TEST_CASE("曲の位置：nextHead() は、飛んだ所をすぐの頭とみなす") {
    Song song;
    song.play(0, 40);
    song.engine.place({{true, 120.0}, 500, true});
    CHECK(song.engine.nextHead(0, 0) == 0);
    CHECK(song.engine.nextHead(0, 1) == 12);
    CHECK(song.engine.nextHead(0, 12) == 12);
    CHECK(song.engine.nextHead(0, 13) == 44);
}

TEST_CASE("曲の位置：製品に渡す拍も、格子の頭での値") {
    Song song;
    for (int at = 0; at < 1000; at += 50) {
        song.engine.place({{true, 120.0, at / 24000.0}, at, true});  // 120 bpm では、1 サンプルが 1/24000 拍
        song.engine.run({}, 0, 50);
        CAPTURE(at);
        CHECK(Heads::beat == doctest::Approx((at + 49) / 32 * 32 / 24000.0).epsilon(1e-9));
    }
}

TEST_CASE("曲の位置：ありえない位置を言われても壊れず、分からないときと同じに数え続ける") {
    Song song;
    song.play(0, 40);
    for (std::int64_t odd : {INT64_MIN, INT64_MAX, INT64_MIN + 1, INT64_MAX - 100}) song.play(odd, 64);
    const At heads = song.heads(0);
    CHECK(heads.size() == 10);
    for (std::size_t i = 0; i < heads.size(); ++i) CHECK(heads[i] == 32 * static_cast<std::int64_t>(i));
}
