// R05：prepare() のたびに確保して、消さない
#include "volund.gen.hpp"

class Sample final : public volund::Effect<Params> {
    void prepare(const volund::Setup&) override { scratch_ = new float[1000](); }
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] + scratch_[i];
    }
    float* scratch_ = nullptr;
};

VOLUND_PLUGIN(Sample)
