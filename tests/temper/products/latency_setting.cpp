// S03：遅延を変えるつまみがあるのに、初期設定での遅延をいつも報告する
#include "delay.hpp"

class LatencySetting final : public Delay {
    void prepare(const volund::Setup& s) override {
        take(s, static_cast<int>(p.size.target() * 0.001 * s.rate));
        told_ = static_cast<int>(0.01 * s.rate);
    }
    void process(volund::Block& b) override { run(b, -1.0f); }
    int latency() const override { return told_; }
    int told_ = 0;
};

VOLUND_PLUGIN(LatencySetting)
