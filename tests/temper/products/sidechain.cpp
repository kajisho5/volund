// S12：サイドチェーンがつながっていないことを考えていない
#define SIDECHAIN true
#include "volund.gen.hpp"

class Sidechain final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] * (1.0f - 0.5f * b.side[c][i]);
    }
};

VOLUND_PLUGIN(Sidechain)
