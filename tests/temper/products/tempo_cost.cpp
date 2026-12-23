// S11：テンポが変わるたびに、重い表を作り直す
#include "volund.gen.hpp"
#include <cmath>

class TempoCost final : public volund::Effect<Params> {
    void control() override {
        if (transport().tempo == last_) return;
        last_ = transport().tempo;
        for (int i = 0; i < 4096; ++i) table_[i] = std::sin(static_cast<float>(i * last_));
    }
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] + 0.0f * table_[i];
    }
    double last_ = 0.0;
    float table_[4096] = {};
};

VOLUND_PLUGIN(TempoCost)
