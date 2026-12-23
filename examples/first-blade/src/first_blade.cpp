#include "volund.gen.hpp"  // volund.toml から作られる
#include <algorithm>
#include <cmath>

// 入力を持ち上げて歪ませ、高い音を丸める。Mix・Output・Bypass は共通の枠が受け持つ
class FirstBlade final : public volund::Effect<Params> {
    float a_ = 1.0f, z_[2] = {};

    void reset() override { z_[0] = z_[1] = 0.0f; }

    void control() override {  // 32 サンプルごとに 1 回。係数の計算はここ
        a_ = 1.0f - std::exp(-6.2831853f * p.tone.now() / rate());
    }

    void process(volund::Block& b) override {
        const bool hard = p.shape == Shape::Hard;
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) {
                const float x = b.in[c][i] * p.drive.gain(i);
                const float y = hard ? std::clamp(x, -1.0f, 1.0f) : std::tanh(x);
                z_[c] += a_ * (y - z_[c]);
                b.out[c][i] = z_[c];
            }
    }
};

VOLUND_PLUGIN(FirstBlade)
