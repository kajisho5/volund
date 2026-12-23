// 開いただけで落ちる
#include "volund.gen.hpp"
#include <cstdlib>

class CrashesOnOpen final : public volund::Effect<Params> {
public:
    CrashesOnOpen() { std::abort(); }

private:
    void process(volund::Block&) override {}
};

VOLUND_PLUGIN(CrashesOnOpen)
