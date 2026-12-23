// S02：こだまの長さを、48 kHz のつもりのサンプル数で書いている
#include "volund.gen.hpp"
#include <algorithm>

class Sample final : public volund::Effect<Params> {
    static constexpr int kSize = 4800;

    void prepare(const volund::Setup& s) override {
        for (float*& x : old_) x = s.buffer<float>(kSize);
    }
    void reset() override {
        for (float* x : old_) std::fill_n(x, kSize, 0.0f);
        at_ = 0;
    }
    void process(volund::Block& b) override {
        for (int i = 0; i < b.frames; ++i) {
            for (int c = 0; c < b.channels; ++c) {
                b.out[c][i] = 0.5f * (b.in[c][i] + old_[c][at_]) * p.drive.gain(i);
                old_[c][at_] = b.in[c][i];
            }
            if (++at_ == kSize) at_ = 0;
        }
    }
    double tail() const override { return kSize / static_cast<double>(rate()); }
    float* old_[2] = {};
    int at_ = 0;
};

VOLUND_PLUGIN(Sample)
