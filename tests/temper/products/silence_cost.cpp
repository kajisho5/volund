// S07：音が小さいと、答えが決まるまで長く計算する
#include "volund.gen.hpp"
#include <cmath>

class SilenceCost final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) {
                float guess = 1.0f;
                for (int n = 0; n < 200 && std::fabs(guess) > std::fabs(b.in[c][i]); ++n) guess *= 0.8f;
                b.out[c][i] = b.in[c][i] + 0.0f * guess;
            }
    }
};

VOLUND_PLUGIN(SilenceCost)
