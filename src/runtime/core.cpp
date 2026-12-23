#include "runtime/core.hpp"
#include "runtime/values.hpp"
#include <algorithm>
#include <chrono>

namespace volund::detail {

void Core::prepare(double rate, int channels, bool offline) {
    channels_ = channels;
    writes_.resize(static_cast<std::size_t>(knobs.size()));
    writeCount_ = writeRead_ = 0;
    wrote_ = false;
    arena_.clear();
    Setup setup;
    setup.rate = rate;
    setup.channels = channels;
    setup.offline = offline;
    Access::arena(setup, arena_);
    Access::rate(fx_, static_cast<float>(rate));
    place({});
    fx_.prepare(setup);
    latency_ = std::max(0, fx_.latency());
}

double Core::weigh(double light) {
    constexpr int kRounds = 5, kGrids = 32;  // まとめて計算する製品があるので、1,024 サンプルずつの平均を比べる
    alignas(64) float in[kMaxChannels][kGrid], out[kMaxChannels][kGrid];
    const float* from[kMaxChannels] = {in[0], in[1]};
    float* to[kMaxChannels] = {out[0], out[1]};
    std::uint32_t seed = 1;
    for (auto& x : in)
        for (float& v : x) v = static_cast<float>(static_cast<std::int32_t>(seed = seed * 1664525u + 1013904223u)) * 1e-10f;
    double seconds[kRounds];
    reset();
    for (double& s : seconds) {
        const auto start = std::chrono::steady_clock::now();
        for (int k = 0; k < kGrids; ++k) {
            knobs.advance(nullptr, 0);
            control();
            process(from, nullptr, to, 0, kGrid);
        }
        s = std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count() / kGrids;
        if (s < light * 0.5) return s;
    }
    std::sort(seconds, seconds + kRounds);
    return seconds[kRounds / 2];
}

void Core::process(const float* const* in, const float* const* side, float* const* out, int from, int frames) {
    knobs.offset(from);
    Block block{frames, channels_, in, out, side, from};
    fx_.process(block);
    if (Access::takeRequests(Access::params(fx_))) collectWrites();
}

// 作り直しが要る設定は、作り直すまで前の値のまま鳴らすので、ここでは変えない
void Core::collectWrites() {
    wrote_ = true;
    for (int i = 0; i < knobs.size(); ++i) {
        ParamBase& p = knobs.param(i);
        if (!Access::requested(p)) continue;
        Access::requested(p) = false;
        if (!knobs.info(i).restart) inbox.set(i, toHost(knobs.info(i), Access::request(p)));
        const auto end = writes_.begin() + writeCount_;
        if (std::find(writes_.begin() + writeRead_, end, i) == end) writes_[static_cast<std::size_t>(writeCount_++)] = i;
    }
}

bool Core::nextWrite(int& knob, double& hostValue) {
    if (writeRead_ == writeCount_) {
        writeRead_ = writeCount_ = 0;
        return false;
    }
    knob = writes_[static_cast<std::size_t>(writeRead_++)];
    hostValue = knobs.info(knob).restart ? toHost(knobs.info(knob), Access::request(knobs.param(knob))) : inbox.wanted(knob);
    return true;
}

}  // namespace volund::detail
