// S11：テンポが届かない（0）と、いつまでも終わらない
#include "volund.gen.hpp"

class TempoHangs final : public volund::Effect<Params> {
    void control() override {
        volatile double beat = 0.0;
        while (beat < 1.0) beat = beat + transport().tempo * 0.001;
    }
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i];
    }
};

VOLUND_PLUGIN(TempoHangs)
