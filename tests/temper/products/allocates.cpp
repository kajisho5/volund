// R01：音の処理の中で、std::vector の大きさを変える
#include "volund.gen.hpp"
#include <vector>

class Allocates final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c) {
            const std::vector<float> copy(b.in[c], b.in[c] + b.frames);
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = copy[static_cast<std::size_t>(i)];
        }
    }
};

VOLUND_PLUGIN(Allocates)
