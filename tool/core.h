// @NOTE@
#ifndef VOLUND_CORE_H
#define VOLUND_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- What you are given. Every pointer is good until your function returns ---- */

/* One knob */
typedef struct volund_knob {
    const float *at;   /* the value at each sample of this stretch, inside process(). NULL if it has steps */
    const float *gain; /* the same as a gain. NULL unless the unit is dB */
    float now;         /* the value at the start of this cell */
    float target;      /* where it is going */
    uint32_t step;     /* which step it is on, from 0 */
    uint32_t slot;     /* for volund_write() */
    bool changed;      /* since the last control() */
} volund_knob;

/* Numbers that are saved with the project and are not a knob. Change them with volund_keep() */
typedef struct volund_saved {
    const float *now; /* the numbers. They do not change in the middle of a cell */
    uint32_t count;   /* how many there are */
    uint32_t slot;
    bool changed;     /* since the last control(): you kept them, or a project was loaded */
} volund_saved;

#define VOLUND_SETUP /* these two are in volund.h as well */
/* The conditions when the sound starts */
typedef struct volund_setup {
    double rate;       /* sample rate (Hz) */
    uint32_t channels; /* 1 or 2 */
    bool offline;      /* the host is bouncing */
    bool live;         /* the recording switch is on: latency() returns 0 */
} volund_setup;

/* The tempo and the position in the song, at the start of the cell. What the host does not tell is 0 (the time signature is 4/4) */
typedef struct volund_transport {
    double tempo; /* beats per minute */
    double beat;  /* beats from the start of the song */
    double bar;   /* the beat at the start of the current bar */
    uint32_t numerator;
    uint32_t denominator;
    bool playing;
} volund_transport;

/* A key was pressed or released */
typedef struct volund_note {
    float hz;        /* the pitch */
    float force;     /* 0 to 1 */
    float bend;      /* where the finger already is, with audio.mpe. See volund_touch */
    float press;
    float slide;
    uint8_t key;     /* 60 is middle C */
    uint8_t channel; /* 0 to 15 */
    bool on;         /* pressed or released */
} volund_note;

/* A finger moved on a key that is down, with audio.mpe */
typedef struct volund_touch {
    float bend;      /* semitones, for this note alone */
    float press;     /* 0 to 1 */
    float slide;     /* -1 to 1 */
    uint8_t key;
    uint8_t channel;
} volund_touch;

/* A pedal moved, with audio.pedals. A release then comes when the finger leaves the key, whatever the pedals do */
typedef struct volund_pedal {
    float depth;     /* 0 is up, 1 is all the way down. A switch counts as down from 0.5 */
    uint8_t kind;    /* VOLUND_SUSTAIN and so on */
    uint8_t channel; /* 0 to 15 */
} volund_pedal;
enum { VOLUND_SUSTAIN, VOLUND_SOSTENUTO, VOLUND_SOFT };

/* Be silent at once, also what rings after its release, with audio.pedals */
typedef struct volund_cut {
    int16_t channel; /* 0 to 15, or -1 for all of them */
    int16_t key;     /* 0 to 127, or -1 for all of them */
} volund_cut;

typedef struct volund_context {
    const struct volund_door *door; /* use the functions below */
    const void *inside;
    float rate; /* sample rate (Hz) */
} volund_context;

/* One stretch of audio */
typedef struct volund_block {
    const volund_context *cx;
    const float *input[2]; /* NULL for a channel that does not exist */
    const float *side[2];  /* the side-chain. NULL if nothing is connected */
    float *output[2];      /* never the same place as the input */
    uint32_t frames;       /* 1 to 32 */
    uint32_t channels;     /* 1 or 2 */
    uint32_t offset;       /* where in the cell it starts (0 to 31) */
    float *const (*outputs)[2];          /* use volund_output() */
    const float *const (*sidechains)[2]; /* use volund_key() */
} volund_block;

/* If this line does not compile, the compiler lays the types out differently from VOLUND: it is for a system that VOLUND does not know */
typedef char volund_layout[sizeof(void *) == 8 && sizeof(bool) == 1 && sizeof(volund_knob) == 40 && sizeof(volund_saved) == 24 && sizeof(volund_setup) == 16 &&
                                   sizeof(volund_transport) == 40 && sizeof(volund_note) == 24 && sizeof(volund_touch) == 16 && sizeof(volund_pedal) == 8 && sizeof(volund_cut) == 4 && sizeof(volund_context) == 24 && sizeof(volund_block) == 88
                               ? 1
                               : -1];

/* ---- What you can ask for ---- */

typedef struct volund_door {
    void (*transport)(const volund_context *cx, volund_transport *to);
    int64_t (*grid)(const volund_context *cx);
    float (*bend)(const volund_context *cx, uint32_t i);
    float (*wheel)(const volund_context *cx, uint32_t i);
    void (*show)(const volund_context *cx, uint32_t which, float x);
    bool (*pressed)(const volund_context *cx, uint32_t button);
    void (*progress)(const volund_context *cx, uint32_t button, float x);
    void (*write)(const volund_context *cx, uint32_t slot, double x);
    void (*keep)(const volund_context *cx, const volund_saved *saved, const float *x);
    void (*send)(const volund_context *cx, uint32_t i, const volund_note *note);
} volund_door;

/* The tempo and the position in the song */
static inline volund_transport volund_transport_of(const volund_context *cx) {
    volund_transport t;
    cx->door->transport(cx, &t);
    return t;
}
/* The number of this cell. If movement and random numbers depend on it, the same place in the song always sounds the same */
static inline int64_t volund_grid_of(const volund_context *cx) {
    return cx->door->grid(cx);
}
/* Pitch bend at sample i, in semitones from -2 to +2 */
static inline float volund_bend_of(const volund_context *cx, uint32_t i) {
    return cx->door->bend(cx, i);
}
/* Modulation wheel at sample i, 0 to 1 */
static inline float volund_wheel_of(const volund_context *cx, uint32_t i) {
    return cx->door->wheel(cx, i);
}
/* Shows a value on a meter in the window: SHOW_... below */
static inline void volund_show(const volund_context *cx, uint32_t which, float x) {
    cx->door->show(cx, which, x);
}
/* Was a button in the window pressed? BUTTON_... below. True once for each press */
static inline bool volund_pressed(const volund_context *cx, uint32_t button) {
    return cx->door->pressed(cx, button);
}
/* How far the work of a button has come, 0 to 1 */
static inline void volund_progress(const volund_context *cx, uint32_t button, float x) {
    cx->door->progress(cx, button, x);
}
/* Sets a knob yourself and has the host record it: volund_write(cx, &p->name, x). Takes effect from the next cell */
static inline void volund_write(const volund_context *cx, const volund_knob *knob, double x) {
    cx->door->write(cx, knob->slot, x);
}

/* Changes all the numbers of one [[saved]]: volund_keep(cx, &p->name, x), where x has p->name.count of them. Takes effect from the next cell */
static inline void volund_keep(const volund_context *cx, const volund_saved *saved, const float *x) {
    cx->door->keep(cx, saved, x);
}

/* Sends a note, with audio.midi_out. `on`, `key`, `channel` and `force` are used:
       volund_note note = {.key = 60, .force = 0.8f, .on = true};
       volund_send(cx, &note);
   In note() it goes out at the time of the note that came in, and in control() at the start of the cell. VOLUND releases whatever still rings when the host stops */
static inline void volund_send(const volund_context *cx, const volund_note *note) {
    cx->door->send(cx, 0, note);
}
/* The same at sample `i` of this stretch */
static inline void volund_send_at(const volund_block *b, uint32_t i, const volund_note *note) {
    b->cx->door->send(b->cx, i, note);
}

/* The sound of another output, OUTPUT_... below. Silent at first. NULL if the host has it switched off, and for the second channel in mono */
static inline float *volund_output(const volund_block *b, uint32_t output, uint32_t channel) {
    return b->outputs[output][channel];
}
/* Adds sound to the main output at sample i. In mono only the left is used. In a product with [[output]], every output starts silent */
static inline void volund_add(const volund_block *b, uint32_t i, float left, float right) {
    b->output[0][i] += left;
    if (b->channels == 2) {
        b->output[1][i] += right;
    }
}
/* Adds sound to another output at sample i. If the host has that one switched off, the sound goes to the main output, so that it is not lost */
static inline void volund_add_to(const volund_block *b, uint32_t output, uint32_t i, float left, float right) {
    float *l = b->outputs[output][0], *r = b->outputs[output][1];
    if (l == NULL) {
        volund_add(b, i, left, right);
        return;
    }
    l[i] += left;
    if (r != NULL) {
        r[i] += right;
    }
}
/* The sound of a side-chain besides the first one, SIDECHAIN_... below. NULL if nothing is connected, and for the second channel in mono */
static inline const float *volund_key(const volund_block *b, uint32_t sidechain, uint32_t channel) {
    return b->sidechains[sidechain][channel];
}

/* ---- The DSP parts: filters, compressors, reverb and so on ----
   volund.h says what there is. Make a part in prepare() with volund_..._new(s), and give it back with volund_free() in destroy(), and in prepare()
   before you make a new one. Call volund_reset() for each in reset() */

#include "volund.h" /* @PARTS@ */

/* Call it in control(), every time, for each part that moves with the song (volund.h says which), after you have changed its settings. It says where in
   the song this cell is, and takes the place of volund_at() and volund_play() */
void volund_follow(void *part, const volund_context *cx);

/* ---- This product ---- */

@PRODUCT@

/* ---- What you write ---- */

/* The state of your sound. Write what is inside: struct core { ... }; */
typedef struct core core;

/* What you leave out is NULL */
typedef struct volund_core {
    uint64_t header; /* write VOLUND_HEADER */
    core *(*create)(void); /* NULL means that there is not enough memory */
    void (*destroy)(core *it);
    bool (*prepare)(core *it, const core_params *p, const volund_setup *s); /* allocate here. false means that there is not enough memory */
    void (*reset)(core *it); /* back to how it was after prepare() */
    void (*control)(core *it, const core_params *p, const volund_context *cx); /* the start of a cell, every 32 samples */
    void (*note)(core *it, const core_params *p, const volund_context *cx, const volund_note *note);
    void (*touch)(core *it, const core_params *p, const volund_context *cx, const volund_touch *touch);
    void (*pedal)(core *it, const core_params *p, const volund_context *cx, const volund_pedal *pedal);
    void (*cut)(core *it, const core_params *p, const volund_context *cx, const volund_cut *cut);
    void (*process)(core *it, const core_params *p, const volund_block *b);
    uint32_t (*latency)(const core *it, const core_params *p); /* in samples */
    double (*tail)(const core *it, const core_params *p); /* seconds until the sound has fallen by 80 dB after the input stops */
    double (*memory)(const core *it, const core_params *p); /* seconds back to the oldest sound that still matters */
} volund_core;

/* Everything but create, destroy and prepare runs on the audio thread: no allocation, no locks, no files */
const volund_core *volund_core_entry(void);

/* Says which header you compiled with */
#define VOLUND_HEADER @HEADER@ULL

#ifdef __cplusplus
}
#endif
#endif
