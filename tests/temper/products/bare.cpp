// つまみが Bypass だけの、正しい製品。直流を取り除くフィルターなので、前の音が長く残る
#define PARAMS 1
#include "volund.gen.hpp"

class Sample final : public volund::Effect<Params> {
    float keep_ = 0.0f, x_[2] = {}, y_[2] = {};

    void prepare(const volund::Setup& s) override { keep_ = 1.0f - 60.0f / static_cast<float>(s.rate); }
    void reset() override { x_[0] = x_[1] = y_[0] = y_[1] = 0.0f; }
    double tail() const override { return 14.0 / 60.0; }  // −120 dB まで
    void process(volund::Block& b) override {
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) {
                const float x = b.in[c][i];
                b.out[c][i] = y_[c] = x - x_[c] + keep_ * y_[c];
                x_[c] = x;
            }
    }
};

VOLUND_PLUGIN(Sample)
