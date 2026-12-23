#include "volund.gen.hpp"  // volund.toml から作られる

class PlainGain final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] * p.gain.gain(i);
    }
};

VOLUND_PLUGIN(PlainGain)
