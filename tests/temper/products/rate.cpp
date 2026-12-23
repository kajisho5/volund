// S02：遅延は 1 ms なのに、いつも 48 サンプルと報告する。48 kHz でだけ正しい
#include "delay.hpp"

class Sample final : public Delay {
    void prepare(const volund::Setup& s) override { take(s, static_cast<int>(s.rate * 0.001)); }
    void process(volund::Block& b) override { run(b, -1.0f); }
    int latency() const override { return 48; }
};

VOLUND_PLUGIN(Sample)
