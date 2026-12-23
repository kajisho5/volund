// S01：process() が呼ばれるたびに 1 回だけ進むので、ブロックの長さで音が変わる
#include "volund.gen.hpp"

class BlockLength final : public volund::Effect<Params> {
    void reset() override { level_ = 0.0f; }
    void process(volund::Block& b) override {
        level_ += (1.0f - level_) * 0.01f;
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] * level_;
    }
    double memory() const override { return 1.5; }  // level_ が 1 に落ち着くまで
    float level_ = 0.0f;
};

VOLUND_PLUGIN(BlockLength)
