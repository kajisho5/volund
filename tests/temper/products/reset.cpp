// S05・S16・S18：reset() でこだまを消さない
#include "delay.hpp"

class Sample final : public Delay {
    void prepare(const volund::Setup& s) override { take(s, static_cast<int>(s.rate * 0.05)); }
    void reset() override {}
    void process(volund::Block& b) override { run(b, 0.5f); }
    double tail() const override { return 0.75; }
};

VOLUND_PLUGIN(Sample)
