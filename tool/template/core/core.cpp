// {{入力を押し込んで歪ませ、高い音を丸める。Mix・Output・Bypass は共通の枠が受け持つ|Pushes the input into distortion and rounds off the highs. The frame takes care of Mix, Output and Bypass}}

#include "../build/core.h"
#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <new>

struct core {
    float a = 0.0f, z[2] = {};

    void reset() {
        z[0] = z[1] = 0.0f;
    }

    /* {{32 サンプルに 1 回。係数はここで計算する|Once every 32 samples. Coefficients are computed here}} */
    void control(const core_params &p, const volund_context &cx) {
        a = 1.0f - std::exp(-6.2831853f * p.tone.now / cx.rate);
    }

    void process(const core_params &p, const volund_block &b) {
        const bool hard = p.shape.step == SHAPE_HARD;
        for (uint32_t c = 0; c < b.channels; c++) {
            for (uint32_t i = 0; i < b.frames; i++) {
                const float x = b.input[c][i] * p.drive.gain[i];
                const float bent = hard ? std::min(std::max(x, -1.0f), 1.0f) : std::tanh(x);
                z[c] += a * (bent - z[c]);
                b.output[c][i] = z[c];
            }
        }
    }
};

const volund_core *volund_core_entry(void) {
    static constexpr volund_core table = {
        .header = VOLUND_HEADER,
        .create = [] {
            void *room = std::malloc(sizeof(core));
            return room ? new (room) core : nullptr;
        },
        .destroy = [](core *it) {
            it->~core();
            std::free(it);
        },
        .prepare = nullptr,
        .reset = [](core *it) { it->reset(); },
        .control = [](core *it, const core_params *p, const volund_context *cx) { it->control(*p, *cx); },
        .note = nullptr,
        .touch = nullptr,
        .process = [](core *it, const core_params *p, const volund_block *b) { it->process(*p, *b); },
        .latency = nullptr,
        .tail = nullptr,
        .memory = nullptr,
    };
    return &table;
}
