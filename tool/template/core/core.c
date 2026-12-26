// {{入力を押し込んで歪ませ、高い音を丸める。Mix・Output・Bypass は共通の枠が受け持つ|Pushes the input into distortion and rounds off the highs. The frame takes care of Mix, Output and Bypass}}

#include "../build/core.h"
#include <math.h>
#include <stdlib.h>

struct core {
    float a, z[2];
};

static core *create(void) {
    return calloc(1, sizeof(core));
}
static void destroy(core *it) {
    free(it);
}
static void reset(core *it) {
    it->z[0] = it->z[1] = 0.0f;
}

/* {{32 サンプルに 1 回。係数はここで計算する|Once every 32 samples. Coefficients are computed here}} */
static void control(core *it, const core_params *p, const volund_context *cx) {
    it->a = 1.0f - expf(-6.2831853f * p->tone.now / cx->rate);
}

static void process(core *it, const core_params *p, const volund_block *b) {
    const bool hard = p->shape.step == SHAPE_HARD;
    for (uint32_t c = 0; c < b->channels; c++) {
        for (uint32_t i = 0; i < b->frames; i++) {
            const float x = b->input[c][i] * p->drive.gain[i];
            const float bent = hard ? fminf(fmaxf(x, -1.0f), 1.0f) : tanhf(x);
            it->z[c] += it->a * (bent - it->z[c]);
            b->output[c][i] = it->z[c];
        }
    }
}

const volund_core *volund_core_entry(void) {
    static const volund_core table = {
        .header = VOLUND_HEADER,
        .create = create,
        .destroy = destroy,
        .reset = reset,
        .control = control,
        .process = process,
    };
    return &table;
}
