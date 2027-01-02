# DSP parts

Filters, distortion, level, reverb, modulation and measurement. They live in `volund::dsp`; what you do not use adds not a single byte to the plugin. They are all written in Rust and use nothing from outside. The sound is bit-identical on every OS and CPU. Programs that are not made with VOLUND can use them too, from C, C++, Python, Swift and more (chapter 24 of the [specification](spec.md)).

## 1. How to use them

Put the parts in your product's struct. They are all called the same way.

| Function you write | What to do |
| --- | --- |
| `prepare()` | `part.prepare(s)`. It takes its storage and remembers the sample rate |
| `reset()` | `part.reset()`. Clears the audio state |
| `control()` | Pass the settings. You may do so every time, once per grid cell (32 samples). The same settings as before are not computed again |
| `process()` | `part.next(…)`, one sample at a time. `c` is the channel number; one part holds both left and right |
| `latency()`, `tail()`, `memory()` | The parts work these out from their current settings. For several in a row, add them up with `latency(&[&self.a, &self.b])` |

- In a product whose sound is in C, C++ or Zig, the same parts are functions: `volund_ladder_new()`, `volund_ladder_set()`, `volund_ladder_run()`. [6.9 of the specification](spec.md) shows how.
- To call `reset()`, `latency()`, `tail()` and `memory()`, write `use volund::dsp::Part;`.
- For parts that take left and right together (`next([l, r])`) in mono, pass the same sound twice and use one side.
- Parts that move, and random numbers, take `cx` in `control()`. They depend on the position in the song, so the same place sounds the same wherever playback starts and however often you export.
- While the speed of a movement or the interval of an echo keeps moving, everything since it began decides the sound. `memory()` grows for that time only.
- While the recording switch is on, parts with latency change to a design with latency 0.

Every template (`--template reverb` and so on, 20 kinds) is made of these parts, except the arpeggiator, which has no sound. Starting from the closest one is the quickest way.

An example: a slightly worn echo that gets darker each time. Overwrite the two files made by `volund new worn-echo` and it builds.

```toml
[plugin]
id       = "com.example.worn-echo"
name     = "Worn Echo"
version  = "0.1.0"
summary  = "A slightly worn echo that gets darker each time"
features = ["delay"]

[maker]
name = "Example Audio"
code = "Exmp"

[frame]
mix    = true
output = true

[[param]]
id      = "drive"
name    = "Drive"
help    = "Drive into the echo. Turn it up for a thicker, denser sound"
unit    = "dB"
min     = 0.0
max     = 24.0
default = 6.0

[[param]]
id      = "time"
name    = "Time"
help    = "Time between echoes. Longer means they come back more slowly"
unit    = "ms"
min     = 20.0
max     = 600.0
default = 320.0
curve   = "log"

[[param]]
id      = "repeat"
name    = "Repeat"
help    = "How much is fed back. Turn it up for more repeats"
unit    = "%"
min     = 0.0
max     = 70.0
default = 45.0

[[param]]
id      = "tone"
name    = "Tone"
help    = "Where each repeat is cut. Turn it down to get dark sooner"
unit    = "Hz"
min     = 800.0
max     = 20000.0
default = 5000.0
curve   = "log"
```

```rust
#![forbid(unsafe_code)]

use volund::dsp::{Bend, Echo, Part, curve, latency, memory, tail};
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct WornEcho {
    bend: Bend,
    echo: Echo,
}

impl Effect for WornEcho {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.bend.prepare(s);
        self.echo.prepare(s, 0.6); // the longest time in seconds
    }
    fn reset(&mut self) {
        self.bend.reset();
        self.echo.reset();
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.echo.set(p.time.now() * 0.001, p.repeat.now() * 0.01, 1.0); // bounce between left and right
        self.echo.tone(120.0, p.tone.now());
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let mut x = [b.input(0)[i]; 2];
            if b.channels() == 2 {
                x[1] = b.input(1)[i];
            }
            let bent = [0, 1].map(|c| self.bend.next(c, x[c] * p.drive.gain(i), curve::clip) * gain(-0.5 * p.drive.at(i))); // take back half of the boost
            let y = self.echo.next(bent);
            (0..b.channels()).for_each(|c| b.output(c)[i] = y[c]);
        }
    }
    fn latency(&self, _: &Params) -> usize {
        latency(&[&self.bend, &self.echo])
    }
    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.bend, &self.echo])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.bend, &self.echo])
    }
}

volund::plugin!(WornEcho);
```

## 2. Splitting by frequency

`q` is the sharpness. 0.7 is flat; higher values raise the area around `hz`.

| Part | Settings | `next` | What it does |
| --- | --- | --- | --- |
| `Filter` | `low_pass(hz, q)`, `high_pass(hz, q)`, `band_pass(hz, q)`, `notch(hz, q)`, `all_pass(hz, q)`, `bell(hz, q, db)`, `low_shelf(hz, q, db)`, `high_shelf(hz, q, db)`, `tilt(hz, db)` | `(c, x)` | A second-order filter. It does not jump, even when the settings move fast. `response(hz)` gives the gain at that frequency, for drawing the curve, at the sample rate it was prepared for. The curve of several in a row is what they give, multiplied |
| `Pole` | `low_pass(hz)`, `high_pass(hz)`, `all_pass(hz)` | `(c, x)` | The lightest one, a first-order filter (6 dB/oct) |
| `Slope` | `low_pass(hz, 24)`, `high_pass(hz, 24)` | `(c, x)` | Cuts steeply, 6 to 96 dB/oct |
| `Ladder` | `set(hz, resonance)` | `(c, x)` | A 24 dB/oct filter made to sing as you turn it. `resonance` is 0 to 1; above 0.91 it keeps sounding by itself |
| `Split<N>` | `set(&[hz, …])` | `(c, x)` → `[f32; N]` | Splits the sound into N bands (2 to 6). Added together, every frequency is back at its original level |
| `Dc` | none | `(c, x)` | Removes the offset of the waveform |
| `Quadrature` | none | `(c, x)` → `(f32, f32)` | Two waves exactly 90 degrees apart at every frequency |
| `Shift` | `set(cx, hz)` | `(c, x)` | Moves every frequency by the same number of Hz |

## 3. Level

`key` is the level of the sound to react to (`l.abs().max(r.abs())`, or the side-chain). Multiply both left and right by the gain that comes back. `reduction()` is the reduction now (dB); hand it to `b.show(…)` and it becomes a meter in the window (5.4 of the specification).

| Part | Settings | `next` | What it does |
| --- | --- | --- | --- |
| `Compressor` | `set(threshold, ratio, knee)`, `speed(attack, release)` | `(key)` → gain | Turns down loud sound. `curve(level)` is the reduction once settled (dB). Has `reduction()` |
| `Gate` | `set(threshold, margin, floor)`, `speed(attack, hold, release)` | `(key)` → gain | Removes quiet sound. It does not close until the level is lower by `margin`, so it does not flutter at the threshold. `is_open()` tells whether it is open. Has `reduction()` |
| `Transient` | `set(attack, sustain)` (dB) | `(key)` → gain | Raises or lowers the start of a sound and what follows it separately |
| `Limiter` | `prepare(s, look_ahead)`, `set(ceiling, release)` | `([l, r])` | Never lets a single sample past the ceiling. `look_ahead` (milliseconds) becomes latency |
| `Follower` | `set(attack, release)` | `(c, x)` → level | Follows the level of a sound |
| `Rms` | `prepare(s, window)` (milliseconds) | `([l, r])` → level | The level over a window of fixed length (RMS). Use it as the `key` of `Compressor` or `Gate` to react to sound that lasts and not to single peaks. It is the mean of both squares, so opposite sides do not cancel; a sound on one side only is 3 dB lower. After `reset()` the window is full of silence |
| `Smooth` | `set(milliseconds)`, `to(goal)` | `()` | Moves smoothly towards a value you computed. Parameters are smooth already and do not need it |

## 4. Distortion

| Part | Settings | `next` | What it does |
| --- | --- | --- | --- |
| `Bend` | none | `(c, x, curve)` | Bends the wave. Less aliasing for 1 sample of latency. Try this one first |
| `Oversample` | `prepare(s, times)` (1, 2, 4, 8) | `(c, x, curve)` | Computes at 2 to 8 times the rate. For strong bending, or to put a filter in between |
| `Crush` | `set(cx, bits, hz)` | `(c, x)` | Lowers the resolution of the sound |

The curve can be any formula that takes an `f32` and returns an `f32`: `f32::tanh`, `|x| x.clamp(-1.0, 1.0)`, `curve::tube` (adds even harmonics), `curve::clip` (clipping with rounded corners), `curve::tape` (saturates gently), `curve::fold` (folds back), `curve::mirror` (brings out one octave up). A curve given to `Bend` must not remember earlier values, because it is called 4 times per sample.

## 5. Time and space

All of these return only the effect. Leave mixing with the original sound to `mix` in `[frame]`.

| Part | Settings | `next` | What it does |
| --- | --- | --- | --- |
| `Reverb` | `wait(ms)`, `tone(low, low_hz, high, high_hz)`, `set(cx, seconds, size, motion)` | `([l, r])` | The sound of a room. Its length (until it falls by 60 dB) is 0.1 to 60 seconds. Changing the length hardly changes the level |
| `Echo` | `prepare(s, longest)`, `set(seconds, feedback, cross)`, `tone(low, high)` | `([l, r])` | Echoes. Changing the time does not bend the pitch. With `cross` at 1 they bounce between left and right |
| `Delay` | `prepare(s, longest)` | `(c, x, samples)` | Delays the sound, also by a fraction of a sample. Split it into `write(c, x)` and `read(c, samples)` to read in as many places as you like |
| `Chorus` | `set(cx, hz, delay, depth, feedback, voices)` | `(c, x)` | Widens the sound as if several people were playing. A short delay with strong feedback makes a flanger |
| `Phaser` | `set(cx, hz, low, high, stages, feedback)` | `(c, x)` | Slowly moves the places that cancel out |
| `Pitch` | `set(cx, semitones)` | `(c, x)` | Changes the pitch. Best for a voice or a single instrument |

### Using a long sound as a filter

`Convolution` sounds as if every sample of the input set off a long sound again: a recording of a room, the cabinet of an amplifier, or an equalizer. It has no latency of its own, at any length up to 60 seconds and any block size ([7.9 of the design document](design.md)). It takes whole blocks instead of single samples:

```rust
fn prepare(&mut self, p: &Params, s: &Setup) {
    self.room.prepare(s, 8.0, Shape::of(p), Shape::design); // at most 8 seconds. The first room is made right here
}
fn control(&mut self, p: &Params, cx: &Context) {
    self.room.ask(cx, Shape::of(p)); // every time. The same shape again costs nothing
}
fn process(&mut self, _: &Params, b: &mut Block) {
    self.room.run(b);
}
```

- `Shape` is a struct of your own (`Clone`, `Copy`, `PartialEq`) with the values that decide the long sound, taken with `target()`. `Shape::design` turns it into an `Impulse`, in the background ([`Job`](spec.md), 6.6). When the shape changes, the sound goes over to the new one without a gap, and what is ringing keeps ringing. A new shape is heard after 20 milliseconds and the time it takes to design it; the end of a long room follows up to a second later.
- `run(b)` replaces the sound of the block. `pass(c, offset, x, y)` does one channel, from `x` to `y`, with `b.offset()` as the offset.
- The answer to `prepare` is also `latency()`. It stays the same until the next `prepare`.
- A product with a `Convolution` does not use the replay memory, because it has a `Job`.

| Making an `Impulse` | What it is for |
| --- | --- |
| `Impulse::new(sound)`, `Impulse::stereo(left, right)` | A sound of your own, at the sample rate of the host. If it was made at another one, add `.resample(48000.0, s.rate)` |
| `Impulse::even(rate, size, gain)` | An equalizer that leaves the shape of the sound alone (linear phase). `gain` takes a frequency in Hz and returns how many times as loud it becomes, as in `band.response(hz)` of a `Filter`. The latency is half of `size` |
| `Impulse::quick(rate, size, gain)` | The same equalizer without latency (minimum phase) |

`latency()`, `len()` and `is_empty()` tell about the finished one. `--template convolution` and `--template linear-eq` are complete products.

## 6. Left and right

| Part | What it does |
| --- | --- |
| `Widen` | `set(amount)` (0 to 1), `next([l, r])`. Widens sound with little difference between left and right. The sum of left and right does not change |
| `to_mid_side([l, r])`, `from_mid_side([m, s])` | Splits into middle and sides, and back |
| `width([l, r], amount)` | Changes the width. 0 makes left and right the same, 1 leaves them as they are |
| `pan(position)` | From −1 (left) to 1 (right), the gains for left and right |

## 7. Motion and random numbers

| Part | Settings | `next` | What it does |
| --- | --- | --- | --- |
| `Lfo` | `Lfo::new(Wave::Sine)`, then `run(cx, hz)` or `run_beats(cx, beats)` | `(c)` → −1 to 1 | A slow movement. `spread` is how far right runs ahead of left. The shapes are `Wave::Sine`, `Triangle`, `Rise`, `Fall`, `Square`, `Steps` and `Drift` |
| `Random` | `Random::new(seed)`, `follow(cx)` | `(c)` → −1 to 1 | Random numbers |
| `Noise` | `Noise::new(seed)`, `follow(cx)` | `white(c)`, `pink(c)` | Noise |

A struct that holds an `Lfo` or the like cannot derive `Default`, so write `impl Default` yourself. To make your own movement, work out its position from `cx.grid()`, the number of the grid cell counted from the start of the song.

## 8. Measuring

| Part | `next` | Answer |
| --- | --- | --- |
| `Loudness` | `([l, r])` | Loudness as the ear hears it (LUFS). Call `follow(cx)` in `control()`, and the value is the same wherever playback starts. `momentary()` is 0.4 seconds, `short_term()` 3 seconds, `integrated()` everything. In mono, pass 0 for the other side |
| `TruePeak` | `(c, x)` → level | The real peak, between the samples |
| `Together` | `([l, r])` | How alike left and right are. `now()` is 1 for the same sound and −1 for opposite sound |
| `Fft` | `prepare(s, size)`, `forward(re, im)`, `back(re, im)` | The strength of each frequency. `size` is a power of 2 |

## 9. Playing from a keyboard

Write the sound of one key as a `Voice`, and `Voices` takes care of the chords. `volund new my-synth --template synth` is the shortest example.

| Part | How to use it | What it does |
| --- | --- | --- |
| `Voices<V, 16>` | `play(note)`, `touch(touch)`, `each(…)`, `next()` → left and right | Spreads the notes over up to 16 voices and adds them up. When there are not enough, the oldest released voice gives way. `play()` returns the voice that just started |
| `Envelope` | `set(attack, decay, hold, release)`, `start()`, `release()`, `next()` → 0 to 1, `now()` | How a note comes and goes. Times are in milliseconds; `hold` is the level it settles at while the key is down (0 to 1) |
| `Osc` | `Osc::new(turn)`, `sine(step, bend)`, `saw(step)`, `square(step)` → −1 to 1 | A wave that keeps turning. `step` is the pitch divided by the sample rate. The corners of the saw and the square are rounded to keep the sound clean |

A `Voice` has five functions: `prepare(s)`, `start(note)`, `release()`, `next()` (left and right) and `done()` (nothing left to hear). Voices are used again and again, so put everything back to the beginning in `start()`.

With `audio.mpe = true`, a single note can be bent, pressed and slid. Call `touch(touch)` of `Voices` in the `touch()` of the product, and write a sixth function in the voice, `touch(touch)`. It is called right after `start()`, and whenever the finger moves. Add `touch.bend` to `cx.bend()` for the pitch; what `touch.press` and `touch.slide` do is up to you.

Hand the settings to every voice with `each()` in `control()`, and to the voice that `play()` returns in `note()`. With only one of the two, a voice that starts in the middle of a grid cell begins with old settings.

## 10. What has been verified

How accurate the parts are, checked every time by VOLUND's own tests (`src/tests/dsp/`). At 48 kHz unless noted.

| Part | What was checked |
| --- | --- |
| All | After `reset()`, bit-identical to a new one. Nothing lasts longer than the `tail()` and `memory()` they answer, even while a knob keeps moving. `next()` allocates no memory. NaN and extreme settings do not break them |
| `Split` | With 2 to 6 bands, the sum is at the original level to ±0.001 dB |
| `Quadrature` | Above 20 Hz, within 0.3 degrees of 90 (44.1 to 192 kHz) |
| `Oversample` | Within 0.002 dB up to 20 kHz. Latency is 39 samples at 2 times, 45 at 4 times and 47 at 8 times; 0 while recording |
| `Bend` | Quiet sound is unchanged up to 20 kHz. Aliasing up to 10 kHz is 18 to 29 dB lower than bending directly (tones of 1.2 and 5 kHz raised 4 times, 5 curves, leaving out what was below −100 dB to begin with) |
| `Limiter` | Not one sample passes the ceiling. Distortion of 200 Hz pushed by 12 dB is −150 dB with 2 milliseconds of look-ahead and −60 dB without |
| `Loudness` | Meets the test cases of the broadcast standard (EBU Tech 3341, 1 to 5) within ±0.1 LUFS |
| `TruePeak` | Within 0.01 dB |
| `Convolution` | The same as multiplying every sample as it is, to −125 dB or better, at 15 lengths up to 26,000 samples. Bit-identical at every block size, also while the sound changes. A change of a sound to its opposite makes no step |
| `Impulse::even` | Within 0.05 dB of a curve with +12 dB at 1 kHz (4,096 samples). In the lows it depends on `size`: a bell of +15 dB at 100 Hz (Q 1) is off by 0.75 dB with 4,096 samples, 0.23 dB with 8,192 and 0.06 dB with 16,384 |
| `Impulse::quick` | Within 0.05 dB of the same curve. The bell at 100 Hz is off by less than 0.01 dB with 4,096 samples |
| `Impulse::resample` | Between 44.1, 48, 88.2, 96 and 192 kHz, within 0.02 dB up to 19 kHz |
| `Reverb` | At middle frequencies the length is 0.94 to 0.98 times the seconds you set. From 0.3 to 12 seconds the level differs by up to 1.5 dB |
