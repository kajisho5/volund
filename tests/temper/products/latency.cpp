// S03：64 サンプル遅らせて、32 と報告する
#include "delay.hpp"

class Latency final : public Delay {
    void prepare(const volund::Setup& s) override { take(s, 64); }
    void process(volund::Block& b) override { run(b, -1.0f); }
    int latency() const override { return 32; }
};

VOLUND_PLUGIN(Latency)
