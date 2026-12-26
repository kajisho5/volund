/* The ready-made DSP parts in a product whose sound is in C: a filter, a chorus that moves with the song, and an LFO that follows its tempo */

#include "../build/core.h"
#include <stdlib.h>

struct core {
    volund_ladder *cut;
    volund_chorus *wide;
    volund_lfo *sway;
};

static core *create(void) {
    return calloc(1, sizeof(core));
}
static void drop_parts(core *it) {
    volund_free(it->cut);
    volund_free(it->wide);
    volund_free(it->sway);
}
static void destroy(core *it) {
    drop_parts(it);
    free(it);
}

static bool prepare(core *it, const core_params *p, const volund_setup *s) {
    (void)p;
    drop_parts(it); /* it can be called again, with another sample rate */
    it->cut = volund_ladder_new(s);
    it->wide = volund_chorus_new(s);
    it->sway = volund_lfo_new(s);
    volund_lfo_shape(it->sway, VOLUND_SINE, 0.25f);
    return it->cut && it->wide && it->sway;
}
static void reset(core *it) {
    volund_reset(it->cut);
    volund_reset(it->wide);
    volund_reset(it->sway);
}

static void control(core *it, const core_params *p, const volund_context *cx) {
    volund_ladder_set(it->cut, p->tone.now, 0.4f);
    volund_chorus_set(it->wide, 0.7f, 9.0f, 3.0f, 0.2f, 2);
    volund_follow(it->wide, cx);
    volund_lfo_beats(it->sway, 1.5f);
    volund_follow(it->sway, cx);
}

static void process(core *it, const core_params *p, const volund_block *b) {
    float wide[2][32], sway[2][32];
    float *const to_wide[2] = {wide[0], wide[1]}, *const to_sway[2] = {sway[0], sway[1]};
    for (uint32_t c = 0; c < b->channels; c++)
        for (uint32_t i = 0; i < b->frames; i++) b->output[c][i] = b->input[c][i] * p->drive.gain[i] * 0.125f;
    volund_ladder_run(it->cut, (const float *const *)b->output, b->output, b->frames);
    volund_chorus_run(it->wide, (const float *const *)b->output, to_wide, b->frames);
    volund_lfo_run(it->sway, to_sway, b->frames);
    for (uint32_t c = 0; c < b->channels; c++)
        for (uint32_t i = 0; i < b->frames; i++) b->output[c][i] = (b->output[c][i] + 0.5f * wide[c][i]) * (0.75f + 0.25f * sway[c][i]);
}

static double tail(const core *it, const core_params *p) {
    (void)p;
    return volund_tail(it->cut) + volund_tail(it->wide);
}
static double memory(const core *it, const core_params *p) {
    (void)p;
    return volund_memory(it->cut) + volund_memory(it->wide) + volund_memory(it->sway);
}

const volund_core *volund_core_entry(void) {
    static const volund_core table = {
        .header = VOLUND_HEADER,
        .create = create,
        .destroy = destroy,
        .prepare = prepare,
        .reset = reset,
        .control = control,
        .process = process,
        .tail = tail,
        .memory = memory,
    };
    return &table;
}
