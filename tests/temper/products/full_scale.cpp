// 正しい見本：音があればいつも ±1 を出すので、Output を最大にすると、ちょうど +24 dBFS になる
#include "volund.gen.hpp"

class FullScale final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = static_cast<float>((b.in[c][i] > 0.0f) - (b.in[c][i] < 0.0f));
    }
};

VOLUND_PLUGIN(FullScale)
