// S16・S17・S18：0.7 秒のこだまがあるのに、memory() が短い
#include "delay.hpp"

class Memory final : public Delay {
    void prepare(const volund::Setup& s) override { take(s, static_cast<int>(s.rate * 0.05)); }
    void process(volund::Block& b) override { run(b, 0.5f); }
    double tail() const override { return 0.75; }
    double memory() const override { return 0.1; }
};

VOLUND_PLUGIN(Memory)
