// 休み：無音が続いたら製品の処理を呼ばず、無音を返す（src/runtime/engine.hpp）
#include "lab.hpp"

using namespace lab;

namespace {

template <class Fx>
void restsAfter(double samples) {
    use<Fx>();
    Rig rig;
    rig.run(gapped(1000, 4000, 0), {}, 1);
    const auto first = std::find_if(rig.parts.begin(), rig.parts.end(), [](const Rig::Part& x) { return x.resting; });
    REQUIRE(first != rig.parts.end());
    CHECK(static_cast<double>(first->at) - 1000.0 >= samples);
    CHECK(static_cast<double>(first->at) - 1000.0 <= samples + 3 * kGrid);  // 端数は格子に切り上げる
}

// 休んだときと、休まなかったときの差。休ませないために、製品が使わないサイドチェーンに音を入れておく
template <class Fx>
double gapDb(const Audio& in, const std::vector<Event>& events = {}, const std::vector<Event>& settings = {}) {
    use<Fx>(kSideInfo);
    const Audio key = noise(in.size());
    Rig rests(settings), awake(settings);
    awake.side = &key;
    const double worst = worstDb(rests.run(in, events), awake.run(in, events));
    CHECK(rests.everRested());
    CHECK_FALSE(awake.everRested());
    return worst;
}

// 残りの長さが、つまみで変わる
struct Long : Gain {
    double tail() const override { return p.level.now(); }
};

}  // namespace

TEST_CASE("休み：無音が memory() 秒と遅延のぶん続いたら休む") {
    restsAfter<Gain>(0);
    restsAfter<Late>(100);
    restsAfter<Echo>(16 * Echo::kEvery * 1.5);  // memory() の既定は、tail() の 1.5 倍
}

TEST_CASE("休み：音が戻ると、休まなかったときとの差は −120 dBFS 未満") {
    const Audio in = bursts(200000, 900, 6000, 21);
    CHECK(gapDb<Gain>(in) < -120.0);
    CHECK(gapDb<Late>(in) < -120.0);
    CHECK(gapDb<Echo>(in) < -120.0);
}

TEST_CASE("休み：Auto gain が入っていても、休まなかったときとの差は −120 dBFS 未満") {
    const Audio in = gapped(48000, 240000, 48000);
    const std::vector<Event> settings = {{0, kAuto, 1}, {0, kGain, 0.75}, {0, kLevel, 0.5}};
    CHECK(gapDb<Gain>(in, {}, settings) < -120.0);
    CHECK(gapDb<Echo>(in, {}, settings) < -120.0);
    CHECK(gapDb<Gain>(in, {{260000, kAuto, 0}}, settings) < -120.0);  // 休んでいる間に切る
}

TEST_CASE("休み：短い無音の間に動かしたつまみも、休まなかったときと同じ速さで近づく（仕様 7.2）") {
    CHECK(gapDb<Gain>(gapped(4000, 2000, 9600), {{4100, kGain, 0.25}}, {{0, kGain, 0.5}}) < -120.0);
    CHECK(gapDb<Gain>(gapped(4000, 200, 9600), {{3990, kBypass, 1}}, {{0, kMode, 1}}) < -120.0);
    const Audio in = bursts(200000, 2000, 2000, 25);
    CHECK(gapDb<Gain>(in, knobs(200000, 900, {kBypass, kMix, kOutput, kDelta, kGain, kMode}, 26)) < -120.0);
    CHECK(gapDb<Late>(in, knobs(200000, 900, {kBypass, kMix, kOutput, kDelta, kGain}, 27)) < -120.0);
}

TEST_CASE("休み：休んでいる間に動かしたつまみは、音が戻った時に効いている") {
    const Audio in = gapped(2000, 28000, 5000);
    CHECK(gapDb<Echo>(in, {{5000, kGain, 0.5}, {5001, kLevel, 0.25}, {5002, kMix, 0.5}}) < -120.0);
    CHECK(gapDb<Late>(in, {{5000, kDelta, 1}, {9000, kGain, 0.25}}) < -120.0);

    const auto run = [&](const std::vector<Event>& events) { return Rig({{0, kGain, 0.5}}).run(in, events); };
    CHECK(differsAt(run({{5000, kBypass, 1}}), late(in, 100), 30000) == -1);
    CHECK(differsAt(run({{5000, kBypass, 1}, {9000, kBypass, 0}}), run({}), 30000) == -1);
}

TEST_CASE("休み：Bypass の間も休み、戻った音はそのまま通る") {
    use<Late>();
    Rig rig({{0, kBypass, 1}});
    const Audio in = bursts(60000, 900, 3000, 22), out = rig.run(in);
    CHECK(rig.everRested());
    CHECK(differsAt(out, late(in, 100)) == -1);
}

TEST_CASE("休み：ずっと続く製品は休まない") {
    use<Hum>();
    Rig rig;
    const Audio out = rig.run(Audio(200000));
    CHECK_FALSE(rig.everRested());
    CHECK(std::none_of(rig.parts.begin(), rig.parts.end(), [](const Rig::Part& x) { return x.silent; }));
    CHECK(std::none_of(out.ch[0].begin(), out.ch[0].end(), [](float x) { return x == 0.0f; }));
    CHECK(rig.tail() == 0xFFFFFFFFu);
}

TEST_CASE("休み：ホストへの「無音」の知らせは、音の入ったブロックに付かない") {
    int wrong = 0, missed = 0, silent = 0;
    const auto check = [&](const Audio& in) {
        for (int cut : {1, 40, 64, -1}) {
            Rig rig;
            const Audio out = rig.run(in, {}, cut);
            bool before = false;  // 前のブロックの終わりで休んでいた
            for (const Rig::Part& part : rig.parts) {
                const auto quiet = [&](const Audio& a) {
                    for (const auto& ch : a.ch)
                        for (std::size_t i = part.at; i < part.at + part.frames; ++i)
                            if (ch[i] != 0.0f) return false;
                    return true;
                };
                silent += part.silent;
                wrong += part.silent && !quiet(out);
                missed += before && quiet(in) && !(part.silent && part.resting);
                before = part.resting;
            }
        }
    };
    const Audio in = bursts(60000, 300, 3000, 23);
    use<Gain>(), check(in);
    use<Late>(), check(in);
    use<Echo>(), check(in);
    CHECK(silent > 0);
    CHECK(wrong == 0);
    CHECK(missed == 0);
}

TEST_CASE("休み：サイドチェーンだけに音があるときは休まない") {
    use<Key>(kSideInfo);
    const Audio key = bursts(30000, 900, 3000, 24);
    Rig rig;
    rig.side = &key;
    CHECK(differsAt(rig.run(Audio(30000)), key) == -1);
    CHECK(Key::connected);
    CHECK(rig.everRested());

    Rig alone;
    alone.run(noise(100));
    CHECK_FALSE(Key::connected);
}

TEST_CASE("休み：残りの長さがつまみで変わったら、ホストに答える長さも変わる") {
    use<Long>();
    Rig rig;
    rig.run(noise(64));
    CHECK(rig.tail() == 0);
    rig.run(noise(64), {{0, kLevel, 0.5}});
    CHECK(rig.tail() == 24000);
}
