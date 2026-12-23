// S02：フィルターの係数を、48 kHz のつもりで作っている
#include "volund.gen.hpp"
#include <cmath>

class Sample final : public volund::Effect<Params> {
    void reset() override { low_[0] = low_[1] = 0.0f; }
    void process(volund::Block& b) override {
        const float a = 1.0f - std::exp(-6.2831853f * 1000.0f / 48000.0f);
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = (low_[c] += a * (b.in[c][i] * p.drive.gain(i) - low_[c]));
    }
    float low_[2] = {};
};

VOLUND_PLUGIN(Sample)
