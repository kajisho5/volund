// 検査項目（docs/spec.md 15 章）
#pragma once
#include "bench.hpp"
#include "text.hpp"

namespace temper {

struct Result {
    enum class State { Passed, Failed, Skipped } state = State::Passed;
    std::string title;            // 何が悪いか。飛ばしたときは、その理由
    std::string found, expected;
    std::string why;              // 分かるときだけ
    std::string measured;         // 合格のときも残す、測った値
};

inline Result passed(std::string measured = {}) { return {Result::State::Passed, {}, {}, {}, {}, std::move(measured)}; }
inline Result failed(std::string title, std::string found, std::string expected, std::string why = {}) {
    return {Result::State::Failed, std::move(title), std::move(found), std::move(expected), std::move(why), {}};
}
inline Result skipped(std::string reason) { return {Result::State::Skipped, std::move(reason), {}, {}, {}, {}}; }
Result stopped(const Broken& e, const std::string& when = {});  // 音の計算の途中で止まった。when は、そのときの条件

struct Item {
    const char* code;
    Result (*run)(const Bench&);
};
extern const std::vector<Item> kSoundItems, kReplayItems, kStateItems, kSafetyItems;

// ---- 何度も使う比べ方 -------------------------------------------------------

struct Gap {
    double level = 0.0;  // 差の最大。片方だけ有限でなければ ∞
    std::size_t at = 0;
};
Gap difference(const Sound& a, const Sound& b, std::size_t from = 0, std::size_t to = SIZE_MAX);
bool quiet(const Bench& b, const Gap& gap);  // 差が −120 dBFS（か、ゆるめた基準）未満か
std::string quietText(const Bench& b);
std::string dbfs(double level, int digits = 1);
std::string gapText(const Bench& b, const Gap& gap, const std::string& where);  // どの設定の、どこで違ったか
bool identical(const Bench& b, const Sound& x, const Sound& y, std::size_t& at);  // ビット単位で同じか。基準をゆるめた項目では、差が小さければよい。at には、最初に違った所が入る
std::string identicalText(const Bench& b);
Take moving(const Bench& b, const Sound& in, const Setting& s, bool move);  // move なら、全部のつまみを動かす

}  // namespace temper
