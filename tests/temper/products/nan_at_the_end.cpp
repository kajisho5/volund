// P01：Drive がいちばん上のときだけ、0 で割る（枠が無音にする）
#include "volund.gen.hpp"

class NanAtTheEnd final : public volund::Effect<Params> {
    void process(volund::Block& b) override {
        const float room = 12.0f - p.drive.now();
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] * (room / room);
    }
};

VOLUND_PLUGIN(NanAtTheEnd)
