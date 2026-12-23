// S10：書き出しのたびに、乱数の種が変わる
#include "volund.gen.hpp"

static std::uint32_t started = 0;

class Bounce final : public volund::Effect<Params> {
    void prepare(const volund::Setup& s) override { first_ = s.offline ? ++started : 1; }
    void reset() override { seed_ = first_; }
    void process(volund::Block& b) override {
        for (int i = 0; i < b.frames; ++i) {
            seed_ = seed_ * 1664525u + 1013904223u;
            for (int c = 0; c < b.channels; ++c) b.out[c][i] = b.in[c][i] * (1.0f + static_cast<float>(seed_ >> 8) * 1e-9f);
        }
    }
    std::uint32_t first_ = 1, seed_ = 1;
};

VOLUND_PLUGIN(Bounce)
