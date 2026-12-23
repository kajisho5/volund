// S12：モノのときにも、2 つ目のチャンネルを読む
#include "volund.gen.hpp"

class Sample final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int i = 0; i < b.frames; ++i) {
            const float side = 0.1f * (b.in[0][i] - b.in[1][i]);
            for (int c = 0; c < b.channels; ++c) b.out[c][i] = b.in[c][i] * p.drive.gain(i) + side;
        }
    }
    double tail() const override { return 0.0; }
};

VOLUND_PLUGIN(Sample)
