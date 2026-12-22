#include "runtime/core.hpp"
#include "runtime/values.hpp"
#include <algorithm>

namespace volund::detail {

void Core::prepare(double rate, int channels, bool offline) {
    channels_ = channels;
    writes_.resize(static_cast<std::size_t>(knobs.size()));
    writeCount_ = writeRead_ = 0;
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

void Core::process(const float* const* in, const float* const* side, float* const* out, int from, int frames) {
    knobs.offset(from);
    Block block{frames, channels_, in, out, side};
    fx_.process(block);
    if (Access::takeRequests(Access::params(fx_))) collectWrites();
}

// 作り直しが要る設定は、作り直すまで前の値のまま鳴らすので、ここでは変えない
void Core::collectWrites() {
    for (int i = 0; i < knobs.size(); ++i) {
        ParamBase& p = knobs.param(i);
        if (!Access::requested(p)) continue;
        Access::requested(p) = false;
        if (!knobs.info(i).restart) knobs.set(i, toHost(knobs.info(i), Access::request(p)));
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
    hostValue = knobs.info(knob).restart ? toHost(knobs.info(knob), Access::request(knobs.param(knob))) : knobs.wanted(knob);
    return true;
}

}  // namespace volund::detail
