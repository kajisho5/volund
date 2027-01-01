/* VOLUND 0.1.0: the DSP parts, for any program. Made by `volund library`, and described in chapter 24 of docs/spec.md

       volund_setup setup = {48000.0, 2, false, false};
       volund_filter *cut = volund_filter_new(&setup);
       volund_filter_low_pass(cut, 1000.0f, 0.707f);
       volund_filter_run(cut, in, out, frames); // as often as you like
       volund_free(cut);

   - _new takes the memory, and returns NULL if there is not enough or if the setup is not possible. volund_free() gives it back.
     All other functions take no memory and wait for nothing, so they can be called on the audio thread.
   - _run lets sound through. `in` and `out` point to one pointer for each channel, each with `frames` numbers behind it. They may be the
     same places. Where `in` has NULL, there is silence, and where `out` has NULL, nothing is written. What is not a finite number counts as 0.
   - The sound does not depend on how it is divided into calls, nor on the system or the CPU: every bit is the same.
   - Settings can change between two calls of _run. Those of the parts that move with the song take effect at the next multiple of 32 samples.
     Values out of range are brought into it.
   - Only one thread may use a part at a time. Different parts can be used on different threads.
   - Every part can be NULL. Then nothing happens.                                                                                        */
#ifndef VOLUND_H
#define VOLUND_H

#include <stdbool.h>
#include <stdint.h>

#define VOLUND_VERSION "0.1.0"

#ifdef __cplusplus
extern "C" {
#endif

#ifndef VOLUND_SETUP
#define VOLUND_SETUP
/* The conditions when the sound starts */
typedef struct volund_setup {
    double rate;       /* sample rate (Hz) */
    uint32_t channels; /* 1 or 2 */
    bool offline;      /* the sound is computed faster or slower than it plays */
    bool live;         /* the parts with latency change to a design with latency 0 */
} volund_setup;

/* The tempo and the position in the song */
typedef struct volund_transport {
    double tempo; /* beats per minute */
    double beat;  /* beats from the start of the song */
    double bar;   /* the beat at the start of the current bar */
    uint32_t numerator;
    uint32_t denominator;
    bool playing;
} volund_transport;
#endif

/* ---- For every part ---- */

/* Gives the memory back. The part is gone after this. NULL does nothing */
void volund_free(void *part);
/* Forgets the sound, but not the settings. What comes after it is bit-identical to a new part with the same settings */
void volund_reset(void *part);
/* Where in the song the next sample is, counted in samples. It moves on by itself, so call it only when playback starts or jumps.
   Parts that move with the song (it says so where they are) then sound the same at the same place, however often you play it */
void volund_at(void *part, int64_t sample);
/* The tempo, and the beat of the next sample. Only volund_lfo_beats() needs it. Call it again when the tempo changes or playback jumps */
void volund_play(void *part, const volund_transport *song);
/* How many samples late the sound comes out */
uint32_t volund_latency(const void *part);
/* Seconds until the sound has fallen by 80 dB after the input stops, with the settings of now. Infinite if it never does */
double volund_tail(const void *part);
/* Seconds back to the oldest sound that still has a part in the sound of now */
double volund_memory(const void *part);
/* The version of the library, the same as VOLUND_VERSION if the header belongs to it */
const char *volund_version(void);

/* ---- Filters ---- */

/* A filter whose shape you choose with one of its functions. Until you do, it lets everything through */
typedef struct volund_filter volund_filter;
/* A filter that cuts gently, by 6 dB per octave */
typedef struct volund_pole volund_pole;
/* Takes away a constant offset (DC) */
typedef struct volund_dc volund_dc;
/* A filter that cuts steeply */
typedef struct volund_slope volund_slope;
/* Splits sound into 2 to 6 bands. Added together, every frequency is back at its original level */
typedef struct volund_split volund_split;
/* A low-pass with a resonance that can sing */
typedef struct volund_ladder volund_ladder;
/* Makes two copies of the sound, a quarter turn apart at every frequency */
typedef struct volund_quadrature volund_quadrature;
/* Moves every frequency by the same number of Hz. It moves with the song */
typedef struct volund_shift volund_shift;

volund_filter *volund_filter_new(const volund_setup *setup);
/* The shapes. q is how narrow or how sharp it is (0.707 is flat), db is how much it lifts or lowers */
void volund_filter_low_pass(volund_filter *it, float hz, float q);
void volund_filter_high_pass(volund_filter *it, float hz, float q);
void volund_filter_band_pass(volund_filter *it, float hz, float q);
void volund_filter_notch(volund_filter *it, float hz, float q);
void volund_filter_all_pass(volund_filter *it, float hz, float q);
void volund_filter_bell(volund_filter *it, float hz, float q, float db);
void volund_filter_low_shelf(volund_filter *it, float hz, float q, float db);
void volund_filter_high_shelf(volund_filter *it, float hz, float q, float db);
/* Lifts the high side by db and lowers the low side by as much */
void volund_filter_tilt(volund_filter *it, float hz, float db);
/* How many times louder it makes this frequency. For drawing the curve */
float volund_filter_response(const volund_filter *it, float hz);
void volund_filter_run(volund_filter *it, const float *const *in, float *const *out, uint32_t frames);

volund_pole *volund_pole_new(const volund_setup *setup);
void volund_pole_low_pass(volund_pole *it, float hz);
void volund_pole_high_pass(volund_pole *it, float hz);
void volund_pole_all_pass(volund_pole *it, float hz);
void volund_pole_run(volund_pole *it, const float *const *in, float *const *out, uint32_t frames);

volund_dc *volund_dc_new(const volund_setup *setup);
void volund_dc_run(volund_dc *it, const float *const *in, float *const *out, uint32_t frames);

volund_slope *volund_slope_new(const volund_setup *setup);
/* db_per_octave is a multiple of 6 */
void volund_slope_low_pass(volund_slope *it, float hz, uint32_t db_per_octave);
void volund_slope_high_pass(volund_slope *it, float hz, uint32_t db_per_octave);
void volund_slope_run(volund_slope *it, const float *const *in, float *const *out, uint32_t frames);

/* bands is 2 to 6 */
volund_split *volund_split_new(const volund_setup *setup, uint32_t bands);
/* Where it splits: bands - 1 numbers, from low to high */
void volund_split_set(volund_split *it, const float *hz);
/* out has bands x channels pointers: the lowest band of every channel first, then the next band */
void volund_split_run(volund_split *it, const float *const *in, float *const *out, uint32_t frames);

volund_ladder *volund_ladder_new(const volund_setup *setup);
/* resonance is 0 to 1. At 1 it sings by itself */
void volund_ladder_set(volund_ladder *it, float hz, float resonance);
void volund_ladder_run(volund_ladder *it, const float *const *in, float *const *out, uint32_t frames);

volund_quadrature *volund_quadrature_new(const volund_setup *setup);
/* The two copies go to out and to quarter */
void volund_quadrature_run(volund_quadrature *it, const float *const *in, float *const *out, float *const *quarter, uint32_t frames);

volund_shift *volund_shift_new(const volund_setup *setup);
/* By how many Hz. Negative values go down */
void volund_shift_set(volund_shift *it, float hz);
void volund_shift_run(volund_shift *it, const float *const *in, float *const *out, uint32_t frames);

/* ---- Bending the wave ----

   A volund_curve is a function that says how to bend: it gets the level of one sample and returns another level. `with` is what you
   passed along, for example your own settings. It is called on the thread that calls _run, several times for every sample, and must not
   throw. If it calls math functions of the system, the last digits can differ between systems. Those of the functions volund_curve_...
   below do not, and they can be used as they are, with NULL for `with` */

typedef float (*volund_curve)(void *with, float x);

/* Bends with far less aliasing than when it is computed directly, 1 sample late */
typedef struct volund_bend volund_bend;
/* Computes at 2, 4 or 8 times the rate, for strong bending with hardly any aliasing */
typedef struct volund_oversample volund_oversample;
/* Lowers the resolution: fewer bits, and fewer points per second. It moves with the song */
typedef struct volund_crush volund_crush;

volund_bend *volund_bend_new(const volund_setup *setup);
void volund_bend_run(volund_bend *it, const float *const *in, float *const *out, uint32_t frames, volund_curve curve, void *with);

/* times is 1, 2, 4 or 8 */
volund_oversample *volund_oversample_new(const volund_setup *setup, uint32_t times);
void volund_oversample_run(volund_oversample *it, const float *const *in, float *const *out, uint32_t frames, volund_curve curve, void *with);

/* Bends smoothly, the same above and below */
float volund_curve_tanh(void *with, float x);
/* Like a vacuum tube, differently above and below */
float volund_curve_tube(void *with, float x);
/* Clips, with slightly rounded corners */
float volund_curve_clip(void *with, float x);
/* Folds back instead of clipping */
float volund_curve_fold(void *with, float x);
/* Saturates gently, like tape */
float volund_curve_tape(void *with, float x);
/* Turns the lower half up, which gives a sound one octave up */
float volund_curve_mirror(void *with, float x);

volund_crush *volund_crush_new(const volund_setup *setup);
/* bits is 1 to 24, hz is from 100 up */
void volund_crush_set(volund_crush *it, float bits, float hz);
void volund_crush_run(volund_crush *it, const float *const *in, float *const *out, uint32_t frames);

/* ---- Level ----

   Every time is in milliseconds: the time it takes to cover 63 % of a change. `key` is the level of the sound to react to, one number
   for each sample (from 0; for stereo, usually the larger of left and right). `gain` receives what to multiply the sound by. The two may
   be the same place */

/* Follows the level of a sound */
typedef struct volund_follower volund_follower;
/* The level of a sound over a window of fixed length */
typedef struct volund_rms volund_rms;
/* Turns down loud sound */
typedef struct volund_compressor volund_compressor;
/* Removes quiet sound */
typedef struct volund_gate volund_gate;
/* Raises or lowers the start of a sound and what follows it separately */
typedef struct volund_transient volund_transient;
/* Moves a value towards its goal little by little */
typedef struct volund_smooth volund_smooth;
/* Never lets a single sample past the level you set */
typedef struct volund_limiter volund_limiter;

/* Starts with 1 and 100 ms */
volund_follower *volund_follower_new(const volund_setup *setup);
void volund_follower_set(volund_follower *it, float attack, float release);
/* out receives the level (from 0) */
void volund_follower_run(volund_follower *it, const float *const *in, float *const *out, uint32_t frames);

/* window is its length (up to 10 000) */
volund_rms *volund_rms_new(const volund_setup *setup, float window);
/* level receives one number for each sample, for left and right together (from 0). It can be the key of a compressor or a gate */
void volund_rms_run(volund_rms *it, const float *const *in, float *level, uint32_t frames);

/* Starts with -18 dB, a ratio of 4, a knee of 6 dB, 10 and 100 ms */
volund_compressor *volund_compressor_new(const volund_setup *setup);
/* Divides what goes over threshold (dB) by ratio. knee (dB) is the width over which it sets in gently */
void volund_compressor_set(volund_compressor *it, float threshold, float ratio, float knee);
void volund_compressor_speed(volund_compressor *it, float attack, float release);
/* By how many dB it lowers a sound at level (dB) once settled. For drawing the curve */
float volund_compressor_curve(const volund_compressor *it, float level);
/* By how many dB it is lowering now */
float volund_compressor_reduction(const volund_compressor *it);
void volund_compressor_run(volund_compressor *it, const float *key, float *gain, uint32_t frames);

/* Starts with -50 dB, a margin of 6 dB, down to -80 dB, 0.5, 50 and 100 ms */
volund_gate *volund_gate_new(const volund_setup *setup);
/* Opens above threshold (dB) and closes once the level is margin (dB) below that. Closed, it lowers the sound to floor (dB) */
void volund_gate_set(volund_gate *it, float threshold, float margin, float floor);
/* How fast it opens, how long it waits after the sound gets quiet, and how fast it closes */
void volund_gate_speed(volund_gate *it, float attack, float hold, float release);
bool volund_gate_is_open(const volund_gate *it);
/* By how many dB it is lowering now */
float volund_gate_reduction(const volund_gate *it);
void volund_gate_run(volund_gate *it, const float *key, float *gain, uint32_t frames);

volund_transient *volund_transient_new(const volund_setup *setup);
/* Both in dB, up to 48 either way */
void volund_transient_set(volund_transient *it, float attack, float sustain);
void volund_transient_run(volund_transient *it, const float *key, float *gain, uint32_t frames);

/* Starts with 10 ms */
volund_smooth *volund_smooth_new(const volund_setup *setup);
void volund_smooth_set(volund_smooth *it, float milliseconds);
/* Sets the goal. The first one after the start or after volund_reset() is reached at once */
void volund_smooth_to(volund_smooth *it, float goal);
/* out receives the value at each sample */
void volund_smooth_run(volund_smooth *it, float *out, uint32_t frames);

/* Looks ahead by look_ahead (ms, up to 100). That much becomes latency. Starts with -0.3 dB and 100 ms */
volund_limiter *volund_limiter_new(const volund_setup *setup, float look_ahead);
/* The level never to pass (dB), and how fast it goes back */
void volund_limiter_set(volund_limiter *it, float ceiling, float release);
/* By how many dB it is lowering now */
float volund_limiter_reduction(const volund_limiter *it);
void volund_limiter_run(volund_limiter *it, const float *const *in, float *const *out, uint32_t frames);

/* ---- Space and time ----

   volund_echo, volund_reverb and volund_phaser return only what they add. Mix it with the original yourself */

/* Delays sound. Lengths between samples are read smoothly too */
typedef struct volund_delay volund_delay;
/* Echoes that can get darker each time */
typedef struct volund_echo volund_echo;
/* A reverb. It moves with the song */
typedef struct volund_reverb volund_reverb;
/* Uses a long sound as a filter: a recording of a room, the cabinet of an amplifier. It has no latency at any length */
typedef struct volund_convolution volund_convolution;
/* Widens sound as if several people were playing. It moves with the song */
typedef struct volund_chorus volund_chorus;
/* Cancels out a few frequencies and slowly moves them. It moves with the song */
typedef struct volund_phaser volund_phaser;
/* Changes the pitch but not the length. It moves with the song */
typedef struct volund_pitch volund_pitch;
/* Widens sound that has little difference between left and right. The sum of the two does not change */
typedef struct volund_widen volund_widen;

/* longest is the longest delay (seconds) */
volund_delay *volund_delay_new(const volund_setup *setup, double longest);
/* Delays by the same number of samples all the time */
void volund_delay_run(volund_delay *it, const float *const *in, float *const *out, uint32_t frames, double samples);
/* The delay moves: samples has one number for each sample, for all the channels */
void volund_delay_move(volund_delay *it, const float *const *in, float *const *out, uint32_t frames, const float *samples);

/* longest is the longest time between echoes (seconds) */
volund_echo *volund_echo_new(const volund_setup *setup, double longest);
/* The time between echoes (seconds) and how much is fed back (0 to 1). With cross at 0 they go straight, at 1 they bounce between left and right */
void volund_echo_set(volund_echo *it, float seconds, float feedback, float cross);
/* Where every repeat is cut (Hz). With 20 and 20000, nothing is cut */
void volund_echo_tone(volund_echo *it, float low, float high);
void volund_echo_run(volund_echo *it, const float *const *in, float *const *out, uint32_t frames);

/* Starts with 2 seconds, size 1 and motion 0.5 */
volund_reverb *volund_reverb_new(const volund_setup *setup);
/* How long it lasts until it has fallen by 60 dB (0.1 to 60 seconds), how large the room is (0.2 to 2), and how much it moves (0 to 1) */
void volund_reverb_set(volund_reverb *it, float seconds, float size, float motion);
/* The wait before it begins (ms, 0 to 500) */
void volund_reverb_wait(volund_reverb *it, float milliseconds);
/* How many times as long it lasts below low_hz and above high_hz (0.1 to 2) */
void volund_reverb_tone(volund_reverb *it, float low, float low_hz, float high, float high_hz);
void volund_reverb_run(volund_reverb *it, const float *const *in, float *const *out, uint32_t frames);

/* left and right have count samples each, at the sample rate of setup, and are copied. With right at NULL, left is used for both sides.
   Anything after 60 seconds is left out. To change the sound, make a new part */
volund_convolution *volund_convolution_new(const volund_setup *setup, const float *left, const float *right, uint32_t count);
void volund_convolution_run(volund_convolution *it, const float *const *in, float *const *out, uint32_t frames);

/* Starts with 0.5 Hz, 10 and 4 ms, no feedback and 2 voices */
volund_chorus *volund_chorus_new(const volund_setup *setup);
/* How fast it moves (Hz), the delay and its depth (ms), the feedback (-1 to 1) and the number of voices (1 to 4) */
void volund_chorus_set(volund_chorus *it, float hz, float delay, float depth, float feedback, uint32_t voices);
void volund_chorus_run(volund_chorus *it, const float *const *in, float *const *out, uint32_t frames);

/* Starts with 0.3 Hz, 200 to 2000 Hz, 6 stages and no feedback */
volund_phaser *volund_phaser_new(const volund_setup *setup);
/* How fast it moves (Hz), the range it moves in (Hz), the number of stages (2 to 12; every 2 cancel out one place) and the feedback (-1 to 1) */
void volund_phaser_set(volund_phaser *it, float hz, float low, float high, uint32_t stages, float feedback);
void volund_phaser_run(volund_phaser *it, const float *const *in, float *const *out, uint32_t frames);

volund_pitch *volund_pitch_new(const volund_setup *setup);
/* How many semitones to go up. Negative values go down. The sound is late by 0 to 60 ms, and that keeps moving */
void volund_pitch_set(volund_pitch *it, float semitones);
void volund_pitch_run(volund_pitch *it, const float *const *in, float *const *out, uint32_t frames);

volund_widen *volund_widen_new(const volund_setup *setup);
/* How much to widen, 0 to 1 */
void volund_widen_set(volund_widen *it, float amount);
void volund_widen_run(volund_widen *it, const float *const *in, float *const *out, uint32_t frames);

/* From where to place a sound (-1 is left, 1 is right), the gains for left and right. Wherever it is, it is equally loud */
void volund_pan(float position, float *left, float *right);

/* ---- Movement, noise and random numbers. All of these move with the song ---- */

/* The shapes of a movement */
enum volund_wave {
    VOLUND_SINE,
    VOLUND_TRIANGLE,
    VOLUND_RISE,   /* straight up, then back at once */
    VOLUND_FALL,   /* up at once, then straight down */
    VOLUND_SQUARE,
    VOLUND_STEPS,  /* jumps to a random height every turn */
    VOLUND_DRIFT   /* moves smoothly between random heights */
};

/* A slow movement (LFO) */
typedef struct volund_lfo volund_lfo;
/* Random numbers. The same place in the song always gives the same ones */
typedef struct volund_random volund_random;
/* Noise. The same place in the song always sounds the same */
typedef struct volund_noise volund_noise;

/* Starts as a smooth wave with 1 Hz */
volund_lfo *volund_lfo_new(const volund_setup *setup);
/* wave is one of volund_wave. spread is how far right runs ahead of left (0.25 is a quarter turn) */
void volund_lfo_shape(volund_lfo *it, uint32_t wave, float spread);
/* Turns per second */
void volund_lfo_hz(volund_lfo *it, float hz);
/* One turn every so many beats. The tempo comes from volund_play(), and is 120 without it */
void volund_lfo_beats(volund_lfo *it, float beats);
/* out receives -1 to 1 */
void volund_lfo_run(volund_lfo *it, float *const *out, uint32_t frames);

/* A different seed gives different numbers */
volund_random *volund_random_new(const volund_setup *setup, uint32_t seed);
/* out receives -1 to 1 */
void volund_random_run(volund_random *it, float *const *out, uint32_t frames);

/* A different seed gives different noise */
volund_noise *volund_noise_new(const volund_setup *setup, uint32_t seed);
/* The same strength at every frequency */
void volund_noise_white(volund_noise *it, float *const *out, uint32_t frames);
/* The same strength in every octave */
void volund_noise_pink(volund_noise *it, float *const *out, uint32_t frames);

/* ---- Measuring ---- */

/* Measures loudness as the ear hears it (LUFS, ITU-R BS.1770). No sound at all is minus infinity. It moves with the song */
typedef struct volund_loudness volund_loudness;
/* Measures the real peak between the samples */
typedef struct volund_true_peak volund_true_peak;
/* Measures how alike left and right are */
typedef struct volund_together volund_together;
/* Splits sound into the strength of each frequency (fast Fourier transform) */
typedef struct volund_fft volund_fft;

volund_loudness *volund_loudness_new(const volund_setup *setup);
void volund_loudness_run(volund_loudness *it, const float *const *in, uint32_t frames);
/* The last 0.4 seconds */
float volund_loudness_momentary(const volund_loudness *it);
/* The last 3 seconds */
float volund_loudness_short_term(const volund_loudness *it);
/* Everything since the start or since volund_reset(). Quiet places are left out, as the standard says */
float volund_loudness_integrated(const volund_loudness *it);

volund_true_peak *volund_true_peak_new(const volund_setup *setup);
/* out receives the largest level around each sample (from 0), about 8 samples late */
void volund_true_peak_run(volund_true_peak *it, const float *const *in, float *const *out, uint32_t frames);

/* Starts with 300 ms */
volund_together *volund_together_new(const volund_setup *setup);
void volund_together_set(volund_together *it, float milliseconds);
void volund_together_run(volund_together *it, const float *const *in, uint32_t frames);
/* 1 is the same sound, 0 is unrelated sound or silence, -1 is opposite sound */
float volund_together_now(const volund_together *it);

/* size is the number of points, 2 to 65536. If it is not a power of 2, the next one is used */
volund_fft *volund_fft_new(uint32_t size);
uint32_t volund_fft_size(const volund_fft *it);
/* From sound to the values of each frequency. re and im are different places with volund_fft_size() numbers each */
void volund_fft_forward(const volund_fft *it, float *re, float *im);
/* From the values of each frequency to sound. After volund_fft_forward(), it gives back the original */
void volund_fft_back(const volund_fft *it, float *re, float *im);

/* ---- For the voices of an instrument. These have one channel ---- */

/* How a note comes and goes (ADSR) */
typedef struct volund_envelope volund_envelope;
/* A wave that keeps turning at its pitch */
typedef struct volund_osc volund_osc;

volund_envelope *volund_envelope_new(const volund_setup *setup);
/* The attack, the decay and the length after the release are in milliseconds. hold is the level while the key is down (0 to 1).
   Starts with 5, 200, 0.7 and 200 */
void volund_envelope_set(volund_envelope *it, float attack, float decay, float hold, float release);
/* The key was pressed */
void volund_envelope_start(volund_envelope *it);
/* The key was released */
void volund_envelope_release(volund_envelope *it);
/* Nothing is left to hear */
bool volund_envelope_done(const volund_envelope *it);
/* out receives 0 to 1 */
void volund_envelope_run(volund_envelope *it, float *out, uint32_t frames);

/* turn is where it starts (0 to 1) */
volund_osc *volund_osc_new(float turn);
/* step is the pitch divided by the sample rate. bend shifts the place at each sample (1 is one turn), or is NULL */
void volund_osc_sine(volund_osc *it, float step, const float *bend, float *out, uint32_t frames);
/* The corners are rounded, which holds down the aliasing */
void volund_osc_saw(volund_osc *it, float step, float *out, uint32_t frames);
void volund_osc_square(volund_osc *it, float step, float *out, uint32_t frames);

#ifdef __cplusplus
}
#endif
#endif
