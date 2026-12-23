// S03：音がまったく出ない
#include "volund.gen.hpp"

class Sample final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = 0.0f;
    }
    double tail() const override { return 0.0; }
};

VOLUND_PLUGIN(Sample)
