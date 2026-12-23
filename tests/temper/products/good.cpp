// 正しい見本：先読みの遅延、こだま、サイドチェーン、段階のあるつまみ、雑音をひととおり使う
#define SIDECHAIN true
#include "volund.gen.hpp"
#include <algorithm>
#include <cmath>

class Sample final : public volund::Effect<Params> {
    void prepare(const volund::Setup& s) override {
        ahead_ = static_cast<int>(std::lround(p.size.target() * 0.001 * s.rate));
        echo_ = static_cast<int>(std::lround(kEcho * s.rate));
        for (int c = 0; c < s.channels; ++c) line_[c] = s.buffer<float>(ahead_), loop_[c] = s.buffer<float>(echo_);
        follow_ = static_cast<float>(1.0 - std::exp(-1.0 / (0.01 * s.rate)));
        channels_ = s.channels;
    }
    void reset() override {
        for (int c = 0; c < channels_; ++c) std::fill_n(line_[c], ahead_, 0.0f), std::fill_n(loop_[c], echo_, 0.0f);
        at_ = loopAt_ = 0;
        level_ = 0.0f;
        seed_ = 1;
    }
    void control() override { hard_ = p.shape == Shape::Hard; }
    void process(volund::Block& b) override {
        for (int i = 0; i < b.frames; ++i) {
            const float key = b.side != nullptr ? std::fabs(b.side[0][i]) : 0.0f;
            level_ += (key - level_) * follow_;
            seed_ = seed_ * 1664525u + 1013904223u;
            const float hiss = static_cast<float>(static_cast<std::int32_t>(seed_)) * 1e-16f;  // -130 dBFS あたり
            const float duck = volund::gain(p.drive[i]) / (1.0f + 4.0f * level_);
            for (int c = 0; c < b.channels; ++c) {
                const float x = line_[c][at_];
                line_[c][at_] = b.in[c][i];
                const float y = x + 0.5f * loop_[c][loopAt_];
                loop_[c][loopAt_] = y;
                const float loud = y * duck;
                b.out[c][i] = hiss + (hard_ ? std::clamp(loud, -1.0f, 1.0f) : loud / (1.0f + std::fabs(loud)));
            }
            if (++at_ == ahead_) at_ = 0;
            if (++loopAt_ == echo_) loopAt_ = 0;
        }
    }
    int latency() const override { return ahead_; }
    double tail() const override { return 15.0 * kEcho; }  // 半分ずつ 14 回で 80 dB 下がる

    static constexpr double kEcho = 0.05;
    float *line_[2] = {}, *loop_[2] = {};
    int ahead_ = 1, echo_ = 1, at_ = 0, loopAt_ = 0, channels_ = 0;
    float follow_ = 0.0f, level_ = 0.0f;
    std::uint32_t seed_ = 1;
    bool hard_ = false;
};

VOLUND_PLUGIN(Sample)
