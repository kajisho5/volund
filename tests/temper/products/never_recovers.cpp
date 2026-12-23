// S06：大きすぎる入力で足し算があふれ、reset() でも消さないので、ずっと NaN を出す（枠が無音にする）
#include "volund.gen.hpp"

class NeverRecovers final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) {
                sum_ = 0.5f * sum_ + b.in[c][i] * b.in[c][i];
                b.out[c][i] = b.in[c][i] + 0.0f * sum_;
            }
    }
    float sum_ = 0.0f;
};

VOLUND_PLUGIN(NeverRecovers)
