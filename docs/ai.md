# Making a product with VOLUND (guide for AI agents)

This one file is enough to make an audio plugin. You can make an effect that takes audio in and gives audio back, mono or stereo, as CLAP and VST3, plus AU for the Mac. Only what works today is described here. What does not exist yet is listed in chapter 8.

You write just the two files below. VOLUND takes care of talking to the host, smoothing parameter changes, saving and loading, the list of sounds in the window, and Bypass, Mix and Output. To give the product sounds of its own, save them in the window and put the files in `presets/` (`volund docs presets`).

- `volund.toml`: the product and its parameters. This is the only place to add or change a parameter. Unknown items are errors
- `src/lib.rs`: the DSP. Implement `Effect` for one Rust struct and end the file with `volund::plugin!(NameOfTheStruct);`. It is an ordinary Rust project, so you can split it with `mod` and use other crates. Working examples are in `examples/`

## 1. Steps

```bash
volund new key-duck && cd key-duck   # create a project from the template, a distortion that already works
# rewrite volund.toml and src/lib.rs into what you want to make
volund check              # check the settings and write the parameter numbers to volund.lock
volund forge              # build; the .clap and .vst3 files appear in build/. --install also puts them where the DAW looks
volund temper             # test the result; --quick runs only the short checks
```

- Install `volund` with `cargo install --git https://github.com/kajisho5/volund`. All it needs is Rust 1.91 or later. `forge --target all` builds for Windows, macOS and Linux on this one computer (you can also pick, as in `--target windows macos`; each goes to its own folder such as `build/windows/`). If something is missing, it tells you how to install it and stops with exit code 3. `volund doctor` looks for all of it at once. Several products can go into one file: `volund docs suite`.
- After the first `forge`, `cargo check`, `cargo test` and rust-analyzer work too. When you change `volund.toml`, run `forge` again (if you forget, compilation stops).
- `new` can start from the kind closest to what you want, as in `--template compressor`: `eq`, `linear-eq`, `compressor`, `limiter`, `gate`, `deesser`, `multiband`, `delay`, `reverb`, `convolution`, `chorus`, `phaser`, `pitch`, `crusher`, `stereo`, `synth`. Without it you get the distortion (`drive`). It derives `id`, `name` and the name of the struct from the name you give it. `summary`, `features`, `[frame]` and `[[param]]` belong to the example, so always rewrite them.
- `temper` also runs the official validators, `clap-validator` and `vst3-validator`. Put them on the PATH, or give their locations in `VOLUND_CLAP_VALIDATOR` and `VOLUND_VST3_VALIDATOR`. On macOS it runs `auval` too.
- Each problem comes with the value found, the expected value, the cause and the fix. `volund explain S04` tells you what a code means and shows a corrected example. Look anything else up by word, as in `volund docs hold` (this guide, the DSP parts, the window parts, how to write a blueprint and the specification are inside the tool; `volund docs --lang en` lists them). "Skipped" does not mean passed. Report every failed or skipped check to a person, with the reason. Never relax a limit just to pass.
- Every command takes `--json`, `--quiet`, `--lang en|ja` (messages, and the texts in the template of `new`, are in English unless you add `--lang ja`) and `-C <folder>`. There are also `look --set drive=12` (after `forge`: draws the window into PNGs in `build/look/`; with `--json`, `parts` lists its parts and `words` every text, with their places), `listen --set drive=12` (after `forge`: sends test sounds through the product and returns level, distortion, frequency response, aliasing, latency, attack and release; an instrument gets notes. Copy the `.clap` before you change the sound, and `--compare old.clap` says what is different. `--input a.wav` sends a sound of your own), `listen --file a.wav` (measures a sound that is already finished, such as an export from a DAW, and gives the place of every click, gap and clipped peak. Neither judges), `repeat take --record --input a.wav` (keeps a sound with the state that made it in the folder `take`; `repeat take` plays it again, also on another computer, and says whether it is the same to the last bit), `assets kick.vstpreset` (says which files a saved sound needs, and which of them are missing or changed here), `gather reports/` (puts the `build/temper/report.json` of several systems side by side), `library` (makes a C library of the DSP parts for programs that are not made with VOLUND, in `build/library/`), `check --all <folder>` (also looks for clashes between products), `forge --debug`, `--clean`, `--no-window` (for games: smaller, the same sound) and `--format clap`, `temper --only S01,R01`, and `temper --record` (at release time, keeps songs of this version and their sound in `tests/states/`; once committed, S14 stops you if the sound of those songs ever changes).
- With `--json`, standard output is JSON and nothing else. Read `ok`, `summary`, `problems` (`severity`, `code`, `title`, `where`, `found`, `expected`, `why`, `fix`; items that are not known are left out), `skipped` (with the reason) and `files`.
- Exit codes: 0 success, 1 a check failed, 2 wrong usage or settings, 3 a tool is missing, 4 the build failed, 5 a person has to confirm, 130 interrupted.

## 2. volund.toml

| Item | Default | Rules |
| --- | --- | --- |
| `plugin.id` | required | Lower-case letters, digits and `-`, joined by dots. Up to 128 characters. Never change it after release |
| `plugin.name` | required | Up to 64 characters. It becomes a file name, so `< > : " / \ \| ? *` and leading or trailing spaces and dots are not allowed |
| `plugin.version` | required | In the form `1.2.3` |
| `plugin.kind` | `"effect"` | Only `effect` for now |
| `plugin.summary` | required | What the product does. Up to 200 characters |
| `plugin.features` | required | Categories. One or more of: `analyzer` `filter` `phaser` `equalizer` `de-esser` `phase-vocoder` `granular` `frequency-shifter` `pitch-shifter` `distortion` `transient-shaper` `compressor` `expander` `gate` `limiter` `flanger` `chorus` `delay` `reverb` `tremolo` `glitch` `utility` `pitch-correction` `restoration` `multi-effects` `mixing` `mastering` `synthesizer` `sampler` `drum` `drum-machine` `note-effect`. The last one has no sound at all: notes in, notes out (an arpeggiator). Any of the four before it makes an instrument: no audio input, plays the notes it receives. Neither can have Mix, Auto gain, Delta or a side-chain |
| `maker.name`, `maker.code` | required | The maker's name (up to 64 characters) and a code of 4 letters or digits (at least one capital; never change it after release) |
| `maker.url` | none | Starts with `https://`. Up to 255 characters |
| `formats.build` | `["clap", "vst3", "au"]` | Formats that cannot be built for the current OS are skipped, and you are told why. `"app"` adds a program that runs without a DAW (`build/app/`, chapter 25 of the specification) |
| `build.core`, `build.linker` | `"rust"`, `"volund"` | `core = "c"`: the DSP is in C, C++ or Zig instead of `src/lib.rs`. Start with `volund new key-duck --core c` (or `cpp`, `zig`) and read `volund docs spec 6.9`. `linker = "system"` is only for products that bring in libraries of C or C++. They are linked with the tools of this computer (gcc on Linux) |
| `audio.layouts` | `["mono", "stereo"]` | The channel counts you support. Input and output always have the same count. With `["stereo"]` there are always 2 channels |
| `audio.sidechain`, `audio.midi_in`, `audio.midi_out`, `audio.mpe`, `audio.pedals` | `false` | Adds a second input (`b.side`). Lets an effect receive notes as well (an instrument does not need it). Lets the product send notes with `send()`. Gives each note a pitch, a pressure and a slide of its own. Hands the depth of the pedals and the real moment of each release to the product |
| `[[output]]`, `[[sidechain]]` | none | `output.id` and `output.name`: one more output of an instrument, for a track of its own (up to 15). `b.add_to(&p.snare, i, [l, r])` adds sound to it, and `b.add(i, [l, r])` to the main one. `sidechain.id` and `sidechain.name`: one more after `audio.sidechain = true` (up to 3), read with `b.key_both(&p.bass, i)`. After a release, add only at the end |
| `audio.replay` | `true` | In heavy products, sound is replayed from memory from the second pass over the same passage on ("Replay memory" in chapter 4). `false` always computes |
| `frame.mix`, `frame.output` | `false` | Add Mix (`volund.mix`, 0 to 100 %; it starts at 100 %, or at the value given, as in `mix = 35`) and Output (`volund.output`, −24 to 24 dB, starts at 0) |
| `frame.autogain`, `frame.delta` | `false` | Add a switch that matches the loudness before and after your processing (`volund.autogain`) and a switch that lets you hear only what your processing changed (`volund.delta`) |

### 2.1 Parameters (`[[param]]`, up to 1,024)

| Item | Default | Rules |
| --- | --- | --- |
| `id` | required | Lower-case letters, digits, `_` and dots, starting with a letter. Up to 64 characters. Must not start with `volund.`. Never change it after release |
| `name`, `help` | required | The name (up to 32 characters; keep it short, because it is shown in the window: U04 fails if it is cut off, or has emoji or letters of Arabic, Thai and the like, which show as □), and what it changes and when to use it (up to 200 characters; shown in the window when the mouse rests on the part, so the same letters) |
| `automate` | `true` | `false` is for things the host must not record, such as a listen switch |
| `restart` | `false` | `true` is for a parameter that has to start over from `prepare()` when it changes. Use it when the parameter changes the latency. It can no longer be automated |
| Continuous values: `min`, `max`, `default` | required | `min < max`, and `default` within the range |
| `unit` | none | Up to 16 characters. With `"dB"` you can use `.gain(i)` in Rust. `"Hz"` switches to kHz from 1,000, and `"ms"` to s from 1,000 |
| `curve`, `k` | `"lin"` | How the position of the knob maps to the value. See the table below |
| `smooth_ms` | `20` | After a sudden change, the value reaches the new one in a straight line in this time. 0 to 1000. With 0 it changes at the next grid cell |
| `min_label`, `max_label` | none | What to show at the ends (such as `"Off"`). Up to 32 characters |
| Stepped values: `steps` | required | The names of the steps: 2 to 128 of them, up to 32 characters each. Write `default` as the name of a step. The items for continuous values cannot be used. `look` sets the look and movement in the window (also for continuous values; 27 kinds in all, spec 11.1). With `"waveform"` the line takes the shape of the chosen sound |

| `curve` | Value at x (0 to 1) | Good for | Condition |
| --- | --- | --- | --- |
| `lin` | min + x (max − min) | dB, % | |
| `log` | min (max / min)^x | frequency, time | min > 0 |
| `skew` | min + (max − min) x^k | times and amounts that start at 0 | needs `k`; the larger it is, the finer the small values |
| `symlog` | 0 in the middle, finest around 0 | wide ± ranges | min = −max; `k` is 2000 by default |
| `fader` | −50, −20, 0 and 10 dB at 0.25, 0.5, 0.75 and 1; silence (Off) at the far left | volume | min = −100, max = 10, `unit = "dB"` |

In Rust, the dots in an `id` become `_` (`filter.type` is `p.filter_type`). A stepped parameter also gets an enum (`FilterType`). Step names become `Soft Clip` → `SoftClip`, `1/4` → `_1_4`, `-6 dB` → `Minus6DB`. After `forge` you can see the resulting names in `build/volund.rs`.

### 2.2 Pages and numbers

- `[[page]]` (a `name` and 1 to 8 `params`) sets the pages of the window and the order on the host's control surface (for now, control surfaces only in CLAP). If you leave it out, the product's parameters come first and the frame's after them, and the window stays a single sheet as long as they fit. `[ui]` is only needed to change how the window opens: `ui.size` (`[560, 320]` at 100 %; otherwise what the parts need), `ui.zoom` (how far the user can resize it, `[75, 300]` %), `ui.theme` (`"light"`, `"dark"`, or `"auto"`, the default, which follows the OS) and `ui.hidden` (parameter ids to leave out of the window).
- `[[place]]` puts the window together by hand. With one, only what has a `[[place]]` is in the window, so start from `volund look --places`, which writes all of them to `build/look/places.toml` just as they are now. `place.id` is what goes there (a parameter, readout or action, or `volund.title`, `volund.sounds`, `volund.pages`), `place.at` its top left (`[28, 84]`, required), `place.scale` how large (0.5 to 4), `place.width` a width for names, buttons and wide meters, `place.page` the only page it is on. For a curve to drag, write `place.look = "eq"`, `"compressor"` or `"envelope"` instead of `id`, with its parameters in `place.bands` (`eq`) or `place.knobs`; the templates `eq` and `compressor` have one. `place.look = "keyboard"` is a keyboard to play with the mouse (the template `synth` has one), `"compare"` switches between A and B, and `"file"` is where the file named in `place.file` is chosen. For a part of your own, write `place.own = "parts::pad"` instead of `id`: a function in the product that returns a `Box<dyn Piece>`, with `place.params` (the parameters it moves) and `place.readout` (what it hears). `volund docs window 1.1` has a complete one.
- `[[readout]]` (up to 8) is a meter in the window. `readout.id` and `readout.name` (up to 32 characters) are required. `readout.kind` is `"input"`, `"output"` or `"change"` (the sound in, the sound out, and what differs between them; writing it is enough), `"gain-reduction"` (dB turned down; `readout.max` is the end of the scale, 18 by default) or `"value"` (default; the scale runs from `readout.min` to `readout.max`, 0 to 1 by default, and `readout.unit` is its unit). For the last two, hand the value over at the end of `process()`, as in `b.show(&p.gr, self.squeeze.reduction());` (dB turned down is a positive number). `readout.look` picks how it is shown (88 looks, among them graphs, solids, water, fire and light; see 11.1 of the specification and `volund docs looks`).
- `[[action]]` (up to 8) is a button in the window. `action.id`, `action.name` (up to 32 characters) and `action.help` are required. `action.look` is the look: `"lap"` (default), `"ink"`, `"cut"`, `"strike"`, `"stack"`, `"curl"`, `"twang"`, `"keys"`, `"eclipse"`, `"ripple"`, `"shut"`, `"halftone"`, `"well"`. A button counts when you let go; set `action.hold` to `true` and it counts after 0.9 seconds of pressing (for clearing things). Ask `if cx.pressed(&p.learn) { … }` in every `control()`. For something that takes a while, show a progress of 0 to 1 with `cx.show(&p.learn, 0.4)`. Presses are not saved, so put the result into a parameter with `cx.write(…)`.
- `[[saved]]` (up to 8) is a row of numbers that is saved with the project and is not a knob, such as a learned noise profile. `saved.id` is required, `saved.count` is how many (1 to 4096, default 1), `saved.default` what they are at first (0). In Rust, `p.profile.now()` is `&[f32; 64]`, `cx.keep(&p.profile, &numbers)` (or `b.keep`) changes it from the next grid cell, and `p.profile.changed()` tells when to compute from it again (also after a project was opened). The numbers stay after `reset()`. `saved.preset` (false) puts them into presets: write `true` only if they are part of a sound. After a release, never change `id` or `count`. **`[[file]]`** (up to 8) is a WAV the user drops on the window or chooses there: `file.id`, `file.name`, `file.max_mb` (64, up to 512), and a `[[place]]` with `look = "file"`. `p.sample.now()` is `Option<&Wave>`: `None` means silence. A voice keeps `p.sample.now().cloned()` and plays it with `wave.at(place)`. The project keeps only where the file is. The template `sampler` is a complete one.
- The parameter numbers are kept in `volund.lock`. The host remembers values by these numbers, so neither a person nor an AI edits the file. Commit it together with `volund.toml`. Once committed, a parameter's range, curve and order of steps cannot change (C03). What you can do is add a parameter under a new `id`, remove one, add steps at the end, and edit the name, the help text, the default, the unit and `smooth_ms`. In a folder without git, C03 applies even before a commit. If nobody has received the product yet, delete `volund.lock` and run `volund check` again.

## 3. The Rust API

Start with `use volund::prelude::*;` and `volund::params!();`. Give the struct `Default`, implement `Effect`, and write `volund::plugin!(NameOfTheStruct);` exactly once (chapter 5 shows the shape). Use `sin`, `exp`, `powf` and so on from the standard library as usual. VOLUND's own versions run underneath, and the answers are bit-identical on every OS and CPU. Parts for filters, distortion, compressors, reverb, echoes, modulation, random numbers, FFTs and more are in `volund::dsp`. Read [DSP parts](parts.md) before you use them, and look for one that fits before you write your own.

**Grid**: the audio is divided into cells of 32 samples (`GRID`). During playback they are counted from the start of the song, and otherwise from where the sound began. Parameter changes take effect at the start of the next cell.

| Function you write (`p` is `&Params`) | When it is called | What it does |
| --- | --- | --- |
| `fn process(&mut self, p, b: &mut Block)` (required) | Every 1 to 32 samples. One grid cell may be split into several calls | Writes the whole output |
| `fn control(&mut self, p, cx: &Context)` | Once at the start of each grid cell, before `process()`, and once right before `reset()` | Computes coefficients from the parameters |
| `fn note(&mut self, p, cx: &Context, note: &Note)` | At the time of a note. `process()` is split there | A key went down if `note.on`, up if not. `note.key`, `note.hz()`, `note.force` (0 to 1). Hand chords to `volund::dsp::Voices`. VOLUND takes care of the pedal. `cx.bend()` is the bend in semitones. With `audio.mpe`, also write `fn touch(&mut self, p, cx, touch: &Touch)` and hand it to `Voices::touch()`: `touch.bend` (semitones, added to `cx.bend()`), `touch.press` (0 to 1), `touch.slide` (−1 to 1) for one note. With `audio.pedals`, a release comes when the finger leaves the key: write `fn pedal(&mut self, p, cx, pedal: &Pedal)` (`pedal.kind`, `pedal.depth` 0 to 1) and `fn cut(&mut self, p, cx, cut: &Cut)`, and let notes ring yourself (`volund docs spec 5.6`) |
| `fn reset(&mut self)` | After `prepare()`, on stop, on a jump, and when returning from rest, Bypass or replay | Puts all audio state back to the beginning |
| `fn prepare(&mut self, p, s: &Setup)` | Before the start, and whenever the sample rate or a `restart` parameter changes | Gets its buffers and computes what depends on the rate |
| `fn latency(&self, p) -> usize` | Once, right after `prepare()` | Returns the latency in samples. Default 0 |
| `fn tail(&self, p) -> f64` | After `reset()` and when a parameter moves | Returns the seconds until the sound falls by 80 dB after the input stops. Default 0.1 |
| `fn memory(&self, p) -> f64` | At about the same times, and while the input is silent | Returns how many seconds back the input still affects the sound now (until it falls by 120 dB). Default 1.5 times `tail()` |
| `fn history(&self, p) -> Option<usize>` | When a host starts in the middle of a song | Return `Some(n)` only if input from more than n samples ago cannot change the output by even one bit: a gain (`Some(0)`), a delay line without feedback, a linear-phase filter. Here `latency()` is counted. Return the longest one for all positions of the knobs and all tempos (`p` is only for knobs with `restart`). With an ordinary filter, an envelope, feedback, an LFO of its own, `write()` or random numbers, leave it out. Default `None` |

`type Params = Params;` is required too. `prepare()` and `latency()` run on the main thread. The others may run on the audio thread, so follow the rules in chapter 4. Continuous parameters have the type `Range` (`Level` for dB), stepped ones `Choice<Shape>`. Numbers are `f32`. Pass parameters to your own functions by reference.

| Reading a parameter | What it returns |
| --- | --- |
| `p.drive.at(i)` | The value at sample i of this `process()` call, on its smooth way to the target |
| `p.drive.gain(i)` | The same value as a gain. Only for parameters with `unit = "dB"` |
| `p.tone.now()` | The value at the start of the grid cell. Use it in `control()` to compute coefficients |
| `p.size.target()` | The value the knob points to. Use it in `prepare()`, `tail()` and `memory()` |
| `p.shape == Shape::Hard`, `match p.shape.now()` | Steps |
| `p.tone.changed()` | Whether it changed since the last `control()`. Also `true` while it is moving and the first time after `reset()` |

| `Setup` (`s`), `Block` (`b`), `Context` (`cx`) | Meaning |
| --- | --- |
| `s.rate` (`f64`), `s.channels`, `s.offline`; `b.rate()`, `cx.rate()` (`f32`) | Sample rate, number of channels (1 or 2), and whether this is an offline export |
| `s.buffer::<f32>(n)` | Storage for n values (`Buffer<f32>`, used as a slice), filled with 0 |
| `b.frames()`, `b.channels()` | Number of samples (1 to 32) and of channels (1 or 2) |
| `b.io(c)` | Input and output of channel c (`&[f32]` and `&mut [f32]`), each `b.frames()` long. For only one of them, use `b.input(c)` or `b.output(c)`. To read or write left and right together, `b.both(i)` and `b.put(i, [l, r])` |
| `b.stereo()` | Left and right together: `Some(([l, r], [out_l, out_r]))`. `None` in mono |
| `b.side(c)` | `b.side_both(i)` gives left and right together. The side-chain. `None` or silence when nothing is connected. Which one depends on the host, so let a parameter decide whether to use it |
| `b.offset()` | Where in the grid cell this call starts (0 to 31). To move in a straight line within the cell to a value set in `control()`, use the position `(b.offset() + i) / 32` |
| `cx.grid()` | The number of the grid cell, counted from the start of the song during playback. Work out your own movement and random numbers from it |
| `b.transport()`, `cx.transport()` | The position in the song: `playing`, `tempo` (beats per minute; 0 if unknown, so decide what speed to use then), `beat` (beats since the start of the song), `bar` (the beat where the current bar starts), `numerator` and `denominator` (4/4 if unknown). Beats are quarter notes |
| `b.write(&p.trim, v)`, `cx.write(…)` | Sets a parameter to a value the product decided, and has the host record it. It takes effect at the next grid cell. For steps: `cx.write(&p.shape, Shape::Hard)` |
| `gain(db)`; `cx.send(&note)`, `b.send(i, &note)` | Turns dB into a gain (−120 to +60 dB). Sends a note made with `Note::on(key, force)` or `Note::off(key)`: at the time of the note in `note()`, at sample i in `process()`. VOLUND releases what still rings at `reset()` |
| `Job<In, Out>` | Heavy computing in the background, such as designing a long filter: `job.start(s, question, work)` in `prepare()`, `job.ask(cx, question)` once in every `control()`. `job.now()` is the answer to use, which changes 20 ms after the question. To go over smoothly, compute with `job.before()` too while it is `Some`, and mix with `job.mix(b).at(i)` (0 → 1). For a long sound as a filter, or a linear-phase EQ, `dsp::Convolution` does all of this |

## 4. Rules

**The audio thread** (`process`, `control`, `reset`, `tail`, `memory`)
- Do not allocate or free memory, take locks, wait, touch files or print. Resizing a `Vec`, making a `String` or a `Box`, and `format!` and `println!` all allocate.
- Keep buffers of a fixed size as arrays inside the struct. For those that depend on the rate or a parameter, get a new one from `s.buffer::<f32>(n)` in every `prepare()`. Rust code cannot read the range of a parameter. For a delay whose length moves, write the largest size as a constant.

**Input and output**
- Always write all `b.channels()` × `b.frames()` samples of the output, and do not add to what is there. Do not assume 2 channels or 32 samples.
- VOLUND turns NaN and ∞ in the input into 0. Tiny values close to 0 are treated as 0 as well. Extremely large values do arrive. If you output NaN or ∞, the rest of that grid cell is silent and `reset()` is called. After a panic (such as reading past the end of an array) the plugin goes silent and stays stopped until it is started again. The DAW does not crash.

**The grid**
- Steps, `now()` and `transport()` do not change in the middle of a grid cell. Compute coefficients in `control()`.
- Do not advance anything by the number of `process()` calls. Advance it per sample, or in `control()`.
- If left and right share one value (such as a level follower), make samples the outer loop and channels the inner one. The other way round, the result depends on the block size.

**State**
- After `reset()`, the sound must be bit-identical to that of a new instance. Put everything back: filters, delays, LFO positions, random seeds, and values you smooth yourself.
- When the input and the side-chain have been silent for `memory()` seconds, VOLUND stops computing. When sound returns, it starts from `reset()`.
- Replay memory: in heavy products, the second time the same passage passes with the same sound and settings, VOLUND returns the sound it remembers without calling `process()`. When something changes, it calls `reset()` and catches up by running the audio from `memory()` seconds earlier. So only the input, the parameters, `transport()`, `cx.grid()` and what `reset()` restores may decide the sound. Do not let it depend on the time of day, the OS's random numbers, `static` variables, the iteration order of a `HashMap`, branches on the OS or CPU, or anything shared with another instance. Products that receive or send notes do not use replay memory. S16 and S18 are skipped. S17 still checks playback from the middle.
- If an LFO has to keep moving during silence, return `f64::INFINITY` from `memory()`. Products that sound without any input (noise, oscillators) return it from `tail()`. Do not include `latency()` in `tail()` or `memory()`. VOLUND adds it. Rough lengths: for something that repeats every T seconds at g times the level, T (1 + ln 0.0001 / ln g) (use 0.000001 for `memory()`). For something that decays with a time constant of t seconds, 9.3 t (13.9 t for `memory()`).

**Other rules**
- Do not write Mix, Output or Bypass yourself. Choose them in `[frame]`. VOLUND delays the dry signal by `latency()` so that both line up.
- Make every value that decides the sound a parameter, or a `[[saved]]` row if it is not a knob. Nothing else is saved.
- Call `write()` only once, when a person asked for something and the value has been decided. Writing without being asked fails the official validator. For a product that listens and then decides, make an `Off` and `On` parameter (`automate = false`) and write when it goes back to `Off`.

## 5. Example: ducking from a side-chain

It uses buffers, look-ahead latency, a parameter that restarts, steps and a side-chain. Copy it over the two files that `volund new key-duck` made, and it builds.

```toml
[plugin]
id       = "com.example.key-duck"
name     = "Key Duck"
version  = "0.1.0"
summary  = "Turns the sound down while the side-chain plays"
features = ["compressor"]
[maker]
name = "Example Audio"
code = "Exmp"
[audio]
sidechain = true

[[param]]
id      = "amount"
name    = "Amount"
help    = "How far the sound goes down when the side-chain is at its loudest"
unit    = "dB"
min     = 0.0
max     = 24.0
default = 12.0

[[param]]
id      = "speed"
name    = "Speed"
help    = "How fast the volume comes back. Fast suits fast songs"
steps   = ["Fast", "Slow"]
default = "Fast"

[[param]]
id      = "ahead"
name    = "Look Ahead"
help    = "Look-ahead. The longer it is, the further the sound is already down when the key sound starts. Adds as much latency"
unit    = "ms"
min     = 0.0
max     = 10.0
default = 5.0
restart = true
```

```rust
//! Turns the sound down while the side-chain plays. The sound is delayed a little so that it is down in time for the start of the key sound
#![forbid(unsafe_code)]
use volund::prelude::*;
volund::params!(); // generated from volund.toml: Params, and the type of the steps (Speed)

#[derive(Default)]
struct KeyDuck {
    line: [Buffer<f32>; 2], // ring buffers for the delay
    at: usize,
    level: f32,
    rise: f32,
    fall: f32,
}

/// How far one sample moves toward the target with a time constant of t seconds
fn pull(t: f64, rate: f64) -> f32 {
    (1.0 - (-1.0 / (t * rate)).exp()) as f32
}
fn seconds(p: &Params) -> f64 {
    if p.speed == Speed::Fast { 0.1 } else { 0.4 }
}

impl Effect for KeyDuck {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        let ahead = (f64::from(p.ahead.target()) * 0.001 * s.rate).round() as usize;
        self.line = [s.buffer(ahead + 1), s.buffer(ahead + 1)];
        self.rise = pull(0.005, s.rate);
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        (self.at, self.level) = (0, 0.0);
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if p.speed.changed() {
            self.fall = pull(seconds(p), cx.rate().into()); // time constant of the return
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let mut key = 0.0_f32;
            for c in 0..b.channels() {
                key = key.max(b.side(c).map_or(0.0, |side| side[i].abs().min(1.0)));
            }
            self.level += (key - self.level) * if key > self.level { self.rise } else { self.fall };
            let down = gain(-p.amount.at(i) * self.level);
            let oldest = (self.at + 1) % self.line[0].len();
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                self.line[c][self.at] = x[i];
                y[i] = self.line[c][oldest] * down;
            }
            self.at = oldest;
        }
    }
    fn latency(&self, _: &Params) -> usize {
        self.line[0].len() - 1
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0 // no sound remains
    }
    fn memory(&self, p: &Params) -> f64 {
        15.0 * seconds(p) // the gain reduction does remain
    }
}

volund::plugin!(KeyDuck);
```

## 6. Common mistakes

| Mistake | Code you see |
| --- | --- |
| A misspelled item, a `min` above `max`, `steps` together with `unit` | C01 |
| A repeated `id`, a Rust keyword, an `id` that starts with `volund.` | C02 |
| Changing the range, curve or order of steps of a committed parameter, or forgetting to commit `volund.lock` | C03 |
| Forgetting `volund::plugin!`, writing it twice, using `.gain(i)` on a parameter that is not in dB, or building with `cargo` instead of `forge` after changing `volund.toml` | Compilation stops |
| Something that moves once per call to `process()`, or a value shared by left and right that moves in a loop with channels on the outside | S01, S08 |
| Coefficients, times or buffer sizes that assume 48 kHz | S02 |
| `latency()` differs from the real delay, the output is not written, `tail()` is too short, or `history()` promises too few samples. `b.out()` is `None` and the sound goes nowhere (use `b.add_to()`) | S03, S04, S23, S24 |
| Something `reset()` forgets to clear, an old value still in use after a second `prepare()`, or a value that is not a parameter (earlier settings, something learned by listening) deciding the sound | S05, S09, S10, S16, S18 |
| Random numbers or the time of day change the sound from one export to the next. Dividing by `tempo` when it is 0 | S10, S11, S18 |
| Not asking about a button with `cx.pressed()`, or advancing what follows a press by the number of `process()` calls. `audio.mpe = true` without reading `touch.bend`. Notes decided by the number of `process()` calls | S19, S20, S21 |
| Reading `b.io(1)` in mono, or changing behaviour on whether `b.side(c)` is `Some` | S12 |
| `memory()` is too short, or an LFO runs on the time since the start (compute it from `cx.grid()`) | S16, S17, S18 |
| The sound gets too loud at extreme settings (+24 dBFS is the limit), or NaN comes out | P01 |
| A change altered the sound of songs from a previous version (for example, the default of a new parameter does not sound like before it was added), or `plugin.id` changed | S14, P04 |
| Allocating memory on the audio thread, or never returning memory you are done with, as with `Box::leak` | R01, R05 |

The checks cannot tell that a parameter works the wrong way round or differently from its `help`, or that the result does not sound good. So measure it with `volund listen --json --set <id>=<value>` at both ends of every parameter, and compare the numbers with what `help` promises. If you keep the arithmetic in separate functions, you can write `#[test]` functions too. In the end, have a person listen.

## 7. What to ask a person for

- Changing the range, curve or order of steps of a committed parameter when there is no other way (`volund check --break`), and changing the sound of songs from previous versions on purpose (raise `version`, then `volund temper --record`). Both work only when a person types the answer at a terminal.
- Relaxing the limit of a check (`[[temper.allow]]` in `volund.toml`, with `check = "P01"`, `value = 50` and `reason = "…"`; only for checks whose limit is a number).
- Opening it in a DAW (`volund forge --install` puts it in the plugin folder of the user, `--uninstall` takes it out), and trying the sound and the parameters.

## 8. What does not work yet

- A window in HTML (`ui.engine` can be written but does nothing), a part that plays samples, 3 or more channels, 64-bit audio, the recording switch (`audio.live`), and short names for control surfaces (`param.short`). A way to load a file from the window and hand it to the audio thread. Write what you need yourself.
- AAX, signing, distribution and license activation (`[sign]`, `[ship]`, `[license]`), and the connection to the user's own AI (`[ai]`). The commands `live`, `mcp`, `seal` and `ship`. The checks S15, P05, R02 to R04, U01, U03, U05, U06, and F04 to F05.
- The results have not been tried in a DAW on Windows or macOS yet (AU has not been tried in any DAW). Before you give a product to anyone, run `volund temper` on that OS.
