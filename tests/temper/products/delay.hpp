// 音を決まったサンプル数だけ遅らせる、見本用の部品
#pragma once
#include "volund.gen.hpp"
#include <algorithm>

class Delay : public volund::Effect<Params> {
protected:
    void take(const volund::Setup& s, int samples) {
        size_ = samples;
        channels_ = s.channels;
        for (int c = 0; c < channels_; ++c) line_[c] = s.buffer<float>(size_);
    }
    void reset() override {
        for (int c = 0; c < channels_; ++c) std::fill_n(line_[c], size_, 0.0f);
        at_ = 0;
    }
    // y = x + feedback * y[-samples]、または feedback が負なら、遅らせるだけ
    void run(volund::Block& b, float feedback) {
        for (int i = 0; i < b.frames; ++i) {
            for (int c = 0; c < b.channels; ++c) {
                const float old = line_[c][at_];
                const float y = feedback < 0.0f ? old : b.in[c][i] + feedback * old;
                line_[c][at_] = feedback < 0.0f ? b.in[c][i] : y;
                b.out[c][i] = y;
            }
            if (++at_ == size_) at_ = 0;
        }
    }
    float* line_[2] = {};
    int size_ = 1, at_ = 0, channels_ = 0;
};
