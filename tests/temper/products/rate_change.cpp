// S09：係数を初めの 1 回しか計算しないので、レートを変えて入れ直すと音が違う
#include "volund.gen.hpp"
#include <cmath>

class RateChange final : public volund::Effect<Params> {
    void prepare(const volund::Setup& s) override {
        if (pull_ == 0.0f) pull_ = static_cast<float>(1.0 - std::exp(-6283.0 / s.rate));
    }
    void reset() override { low_[0] = low_[1] = 0.0f; }
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = low_[c] += (b.in[c][i] - low_[c]) * pull_;
    }
    float pull_ = 0.0f, low_[2] = {};
};

VOLUND_PLUGIN(RateChange)
