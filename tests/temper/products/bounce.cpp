// S10：書き出すたびに、音の大きさが少し変わる
#include "volund.gen.hpp"

static int bounces = 0;

class Sample final : public volund::Effect<Params> {
    void prepare(const volund::Setup& s) override { gain_ = s.offline ? 1.0f + 0.001f * static_cast<float>(++bounces) : 1.0f; }
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] * gain_;
    }
    float gain_ = 1.0f;
};

VOLUND_PLUGIN(Sample)
