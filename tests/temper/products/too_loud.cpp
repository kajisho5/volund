// P01：Drive を上げると、+24 dBFS を大きく超える
#include "volund.gen.hpp"

class TooLoud final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) {
                const float g = volund::gain(p.drive[i]);
                b.out[c][i] = b.in[c][i] * g * g * g * g;
            }
    }
};

VOLUND_PLUGIN(TooLoud)
