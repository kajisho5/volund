// 正しい製品：Shape が Hard の間に聴いた、いちばん大きい音から Drive を決めて書く
#include "volund.gen.hpp"
#include <algorithm>
#include <cmath>

class Sample final : public volund::Effect<Params> {
    void reset() override { peak_ = 0.0f; }
    void control() override {
        if (p.shape == Shape::Soft) peak_ = 0.0f;
        else if (peak_ > 0.0f) p.drive.write(std::clamp(-12.0f - 20.0f * std::log10(peak_), -12.0f, 12.0f));
    }
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) {
                peak_ = std::max(peak_, std::fabs(b.in[c][i]));
                b.out[c][i] = b.in[c][i] * p.drive.gain(i);
            }
    }
    double tail() const override { return 0.0; }
    float peak_ = 0.0f;
};

VOLUND_PLUGIN(Sample)
