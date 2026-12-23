// S04：0.7 秒のこだまがあるのに、残響の長さを報告しない（既定の 0.1 秒のまま）。曲の位置が戻ると、こだまを消す
#include "delay.hpp"

class Sample final : public Delay {
    void prepare(const volund::Setup& s) override { take(s, static_cast<int>(s.rate * 0.05)); }
    void control() override {
        if (transport().beat < beat_) reset();
        beat_ = transport().beat;
    }
    void process(volund::Block& b) override { run(b, 0.5f); }
    double memory() const override { return 1.1; }
    double beat_ = 0.0;
};

VOLUND_PLUGIN(Sample)
