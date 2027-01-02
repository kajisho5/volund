# VOLUND specification

Status: **approved** (2026-12-22). Scope: up to the first release (0.x)
The [design document](design.md) says why things were decided this way. This one only says how they behave. Unless a source is given, the numbers are design values that will be measured and revised as the work goes on.

## 1. Terms

| Term | Meaning |
| --- | --- |
| Product | One plugin made with VOLUND |
| Grid | The division of the audio into cells of 32 samples, counted from the start of the song during playback (7.1) |
| Suite | Several products joined into one file (chapter 13) |
| Frame | The processing VOLUND takes care of, such as Mix, Output and Bypass |
| Number | The number of a parameter that is given to the host. `volund.lock` decides it |
| Value | A number in the unit people read (dB, Hz and so on) |
| Host value | The number given to the host: 0 to 1 for continuous parameters, the position counted from 0 for stepped ones |
| Sheath, inner plugin | The outer plugin used for swapping and isolation, and the plugin itself (chapter 18) |

## 2. The product folder

What `volund new first-blade` creates:

```text
first-blade/
  volund.toml        the product; written by a person (or an AI)
  Cargo.toml         an ordinary Rust project, so any IDE can open it
  src/lib.rs         the DSP
  src/parts.rs       optional; parts of your own for the window (11.2)
  presets/           optional; the sounds that come with the product (chapter 10)
  tests/states/      songs of each released version, and fingerprints of their sound (chapter 15)
  AGENTS.md          rules and commands for AI agents
  CLAUDE.md          one line, "@AGENTS.md"
  .gitignore
```

`--template` picks the kind of product to start from. Every one of them builds and passes all the checks as it is.

| Kind | What it is |
| --- | --- |
| `drive` | Pushes the input into distortion and rounds off the highs. The one you get by default |
| `eq` | Cuts the lows and lifts or lowers four places |
| `linear-eq` | Lifts or lowers three places and leaves the shape of the sound alone (linear phase) |
| `compressor` | Turns the loud parts down to even out the sound. With a side-chain |
| `limiter` | Keeps every sample under the ceiling |
| `gate` | Silences the noise while nothing is played. With a side-chain |
| `deesser` | Turns down only the harsh S sounds of a voice |
| `multiband` | Splits the sound into low, mid and high, and evens out each |
| `delay` | Echoes that follow the tempo and darken |
| `reverb` | From a small room to a cathedral |
| `convolution` | A room made by a formula. The place to put a recorded one |
| `chorus` | Spreads the sound as if several people were playing |
| `phaser` | Moves the notches so that the sound swirls |
| `pitch` | Changes only the pitch |
| `crusher` | Lowers the resolution of the sound |
| `stereo` | Sets the width, and where the lows sit |
| `synth` | A synth played from a keyboard, with chords, pedal and pitch bend |
| `drums` | Four drums, and each can go to a track of its own in the DAW (5.8) |
| `sampler` | Plays one WAV from a keyboard. The user drops it on the window or chooses it there (6.6) |
| `arpeggiator` | Plays the chord you hold one note at a time, in time with the song. Sends notes and has no sound (5.7) |

With `--lang ja`, the comments and help texts in these files are in Japanese. Everything else is the same.

The record of the numbers (`volund.lock`, chapter 4) is made by the first `volund check` or `volund forge`. `new` does not make it, so that the numbers are assigned after you have rewritten the parameters of the template.

`build/` is where the tool puts what it makes. Do not commit it. VOLUND itself also comes from inside the tool: `forge` writes it to `build/volund/`. The VOLUND in a product is always the same version as the tool.

## 3. volund.toml

### 3.1 Example

```toml
#:schema https://raw.githubusercontent.com/kajisho5/volund/main/schema/volund.schema.json

[plugin]
id       = "com.example.first-blade"
name     = "First Blade"
version  = "0.1.0"
summary  = "Pushes the input into distortion and rounds off the highs"
features = ["distortion"]

[maker]
name = "Example Audio"
code = "Exmp"
url  = "https://example.com"

[formats]
build = ["clap", "vst3", "au", "aax"]

[audio]
layouts   = ["mono", "stereo"]
sidechain = false

[frame]
mix    = true
output = true

[[param]]
id      = "drive"
name    = "Drive"
help    = "Amount of distortion. More of it adds harmonics and brings the sound forward"
unit    = "dB"
min     = 0.0
max     = 24.0
default = 6.0

[[param]]
id      = "tone"
name    = "Tone"
help    = "Rounds off the highs. Lower is darker and easier on the ears"
unit    = "Hz"
min     = 500.0
max     = 20000.0
default = 12000.0
curve   = "log"

[[param]]
id      = "shape"
name    = "Shape"
help    = "Kind of distortion. Soft is gentle, Hard has sharp corners"
steps   = ["Soft", "Hard"]
default = "Soft"
look    = "waveform"

[[page]]
name   = "Main"
params = ["drive", "tone", "shape", "volund.mix", "volund.output"]

[ui]
size = [560, 320]
```

### 3.2 Items

An unknown item is an error, so that a typo is never missed.

| Item | Required | Default | Rules |
| --- | --- | --- | --- |
| `plugin.id` | ○ | | Reverse domain. Lower-case letters, digits, `-` and `.`, up to 128 characters. Never changes after release |
| `plugin.name` | ○ | | 1 to 64 characters. Also used as a file name |
| `plugin.version` | ○ | | In the form `1.2.3` |
| `plugin.kind` | | `effect` | Only `effect` for now |
| `plugin.summary` | ○ | | One sentence, up to 200 characters |
| `plugin.features` | ○ | | One or more CLAP features. The categories of the other formats are derived from them |
| `maker.name` | ○ | | 1 to 64 characters |
| `maker.code` | ○ | | 4 letters or digits, at least one capital. Used by AU and AAX |
| `maker.url` | | | Starts with `https://` |
| `formats.build` | | `clap`, `vst3`, `au` | Add `aax` to make AAX as well, and `app` for a program that runs without a DAW (chapter 25). Formats that cannot be built for the OS are skipped, with the reason |
| `build.linker` | | `volund` | `volund` links with the tools that come with Rust. `system` links with the tools of this computer, for products that bring in libraries of C or C++ (chapter 13) |
| `build.core` | | `rust` | The language of the DSP. `c`: a language that can make C functions, such as C, C++ or Zig (6.9) |
| `audio.layouts` | | `mono`, `stereo` | Input and output have the same count |
| `audio.sidechain` | | `false` | `true` adds a second input |
| `output.id`, `output.name` | ○ in `[[output]]` | | One more output of an instrument, up to 15 (5.8). The id follows the rules of `param.id`, the name has up to 32 characters. Never change the order after release |
| `sidechain.id`, `sidechain.name` | ○ in `[[sidechain]]` | | One more side-chain, up to 3 (5.8). Only with `audio.sidechain = true`. The same rules |
| `audio.midi_in` | | `false` | `true` lets an effect receive notes too. An instrument receives them without it (5.6) |
| `audio.midi_out` | | `false` | `true` lets the product send notes (5.7). A `note-effect` sends them without it |
| `audio.mpe` | | `false` | `true` gives each note a pitch, a pressure and a slide of its own (5.6). Only for products that receive notes |
| `audio.pedals` | | `false` | `true` hands the pedals and the real moment of every release to the product (5.6). Only for products that receive notes and do not send any |
| `audio.live` | | `process` | What happens when the recording switch is on. `process` processes with a latency of 0. `bypass` passes the sound through (8.2) |
| `audio.replay` | | `true` | `false` does not use the replay memory (8.3) |
| `frame.mix` and the like | | `false` | Chapter 8. Bypass is always there. For `mix`, the initial value (0 to 100) can be given instead of `true` |
| `param.id` | ○ | | Lower-case letters, digits, `_` and `.`, up to 64 characters. Never changes after release |
| `param.name`, `param.help` | ○ | | Up to 32 characters for the name, 200 for the help text |
| `param.min`, `max`, `default` | ○ if continuous | | Finite numbers. `min < max`, with the default within the range |
| `param.steps` | ○ if stepped | | 2 to 128 of them, with no repeated names |
| `param.curve`, `k` | | `lin` | 5.1 |
| `param.unit` | | none | Used for display |
| `param.min_label`, `max_label` | | none | What to show at the ends (`Off`, `∞` and so on) |
| `param.look` | | the standard form | The look and movement in the window. What can be used depends on the kind of parameter (tables in 11.1) |
| `param.short` | | automatic | Short names for control surfaces, longest first |
| `param.smooth_ms` | | `20` | 0 to 1000 |
| `param.automate` | | `true` | `false` is for monitoring, such as a listen switch. It is always `false` for parameters with `restart = true` |
| `param.restart` | | `false` | For settings that change the latency (7.3). They can no longer be automated |
| `page` | | automatic | Up to 8 per page |
| `readout` | | none | A meter in the window. Up to 8 (5.4) |
| `readout.id` | ○ | | Same rules as `param.id`. The Rust name must not clash with a parameter either |
| `readout.name` | ○ | | 1 to 32 characters |
| `readout.kind` | | `value` | `input` (the sound coming in), `output` (the sound going out), `change` (what differs between the two), `gain-reduction` (dB turned down), `value` (a value the product decides) |
| `readout.look` | | standard | How it is shown. What can be used depends on `kind` (tables in 11.1) |
| `readout.unit` | | none | Only for `value`. Up to 16 characters |
| `readout.min`, `max` | | `0`, `1` | Ends of the scale. Only for `value`. `gain-reduction` takes only `max`, `18` by default |
| `action` | | none | A button in the window. Up to 8 (5.5) |
| `action.id` | yes | | Same rules as `param.id`. Its name in Rust must not repeat that of a parameter either |
| `action.name` | yes | | 1 to 32 characters |
| `action.help` | yes | | 1 to 500 characters. What happens when it is pressed |
| `action.look` | | `lap` | Look and movement (table in 11.1) |
| `action.hold` | | `false` | `false` counts when you press and let go. `true` counts when you keep pressing for 0.9 seconds |
| `saved` | | none | Numbers that are saved with the product and are not a knob. Up to 8 (6.6) |
| `saved.id` | yes | | Same rules as `param.id`. Its name in Rust must not repeat that of a parameter either. Never changes after release |
| `saved.count` | | `1` | How many numbers. A whole number from 1 to 4096 |
| `saved.default` | | `0.0` | What each of them is at first. A finite number |
| `file.id` | yes | | Same rules as `param.id`. A file the user chooses in the window (6.6). Never changes after release |
| `file.name` | yes | | What the window calls it. Up to 32 characters |
| `file.max_mb` | | `64` | The largest file that is read, in MB. A whole number from 1 to 512 |
| `saved.preset` | | `false` | Whether these numbers are part of a sound and go into presets (10.1). All rows with `true` together can have up to 4,096 numbers |
| `ui.size` | | automatic | Width and height at 100 %, 200 to 4000. The parts are drawn in the middle, as large as they fit. With `[[place]]`, they stay where they were put |
| `ui.theme` | | `auto` | `light`, `dark`, or `auto`, which follows the setting of the OS (11.5) |
| `ui.engine` | | `auto` | `auto` and `light` are the light window, `web` the free window in a WebView (11.4) |
| `ui.zoom` | | `[75, 300]` | Lowest and highest scale (%). 100 must be between them |
| `ui.hidden` | | | Ids of parameters that are not in the window on purpose. They can still be moved in the DAW |
| `place.id` | ○ | | What goes there: the id of a parameter, a `[[readout]]` or an `[[action]]`, or `volund.title`, `volund.sounds`, `volund.pages` (11.2). One of `id`, `own` and `look` is needed |
| `place.own` | ○ | | A part of your own: a function in the code of the product, such as `parts::pad`. Instead of `id` |
| `place.look` | ○ | | A curve that moves several parameters: `eq`, `compressor` or `envelope`. Or `keyboard`, `compare` or `file` (11.2). Instead of `id` |
| `place.file` | | | With `look = "file"`, required: the id of the `[[file]]` |
| `place.bands` | | | With `look = "eq"`, required: 1 to 8 bands, each `{ shape, hz, gain, q }` |
| `place.knobs` | | | With `look = "compressor"` or `"envelope"`, required: which parameter does what |
| `place.params` | | | With `own`: the ids of the parameters it moves. Up to 16 |
| `place.readout` | | | With `own`: the id of the `[[readout]]` it hears. With `look = "eq"` or `"compressor"`: the sound it shows. With `look = "file"`: where the sound is now |
| `place.at` | ○ | | `[left, top]` in pixels at 100 %, 0 to 4000. For a meter, the top left of its name |
| `place.scale` | | `1.0` | How many times as large. 0.5 to 4 |
| `place.width` | | what it needs | In pixels before `scale`, 20 to 4000. For names side by side, buttons, wide meters, the rows of the frame, the curves `eq` and `envelope`, `keyboard` and `file`. A wide meter, a curve, a keyboard, a place for a file and `volund.sounds` cannot be narrower than what they draw needs. `volund check` says how much that is |
| `place.page` | | every page | The `name` of a `[[page]]` |
| `temper.allow` | | none | Relaxes the limit of a check. `check`, `value` and `reason` are required |
| `ai.connect` | | `true` | `false` removes the connection to the user's AI (17.3) |
| `sign`, `ship`, `license` | | none | Chapters 19 and 20 |

### 3.3 Details

- A product name cannot contain characters that file names cannot have (such as `/` and `:`), start or end with a dot, or be the name of a Windows device such as `con`.
- `param.id` starts with a letter. Ids that start with `volund.` belong to the frame. In Rust the dots become `_`, so keywords and ids that would become the same name are refused.
- Steps become a Rust enum. The name of the type comes from the id (`filter.type` → `FilterType`), the names of the steps from their text (Soft Clip → `SoftClip`, 1/4 → `_1_4`, -6 dB → `Minus6DB`, C# → `CSharp`). Digits, Latin, Greek and Cyrillic letters, kana, kanji and hangul are used. Everything else is treated as a space, and if nothing remains the step is called by its position counted from 0, as in `Step2`. Steps whose names would be the same, and names that product code uses, such as `Params`, `Block` and `Option`, are refused.
- Numbers are 0, or between 1.2e-38 and 3.4e38 in size, because they are given to the DSP as `f32`.
- `unit` is up to 16 characters; steps, pages and end labels are up to 32. With `steps`, items such as `min`, `max`, `curve`, `unit` and `smooth_ms` cannot be used.
- Writing a `look` that draws a choice between steps for a continuous value is an error. Writing one that cannot be used for the given steps has no effect, and `check` warns about it. Both messages list the ones you can use.
- `skew` needs `k`. The range of `fader` is fixed at −100 to 10 dB.
- Without `page`, the product's parameters come first and the frame's after them (without Bypass), 8 to a page.
- The features `audio-effect`, `instrument`, `mono` and `stereo` are added automatically.
- Any of `synthesizer`, `sampler`, `drum` and `drum-machine` makes the product an instrument (5.6). They cannot be mixed with the features of an effect.
- `note-effect` makes a product without sound, which receives notes and sends notes (5.7). It cannot be mixed with `audio-effect` or the features of an instrument.
- For an item that does not work yet, `check` shows a warning.

## 4. volund.lock

The tool makes it, and people do not edit it. `check` stops you if it is not committed.

```toml
format = 1

[ids]
plugin      = "com.example.first-blade"
maker       = "Exmp"
vst3        = "8f1c2ad09b7e4c55a3d0e6b1f4720c9e"
au_type     = "aufx"
au_subtype  = "FiBl"
aax_product = "FiBl"

[ids.aax_native]
mono   = "FiB1"
stereo = "FiB2"

[[param]]
n     = 1
id    = "volund.bypass"
kind  = "step"
count = 2
steps = ["Off", "On"]

[[param]]
n     = 4
id    = "drive"
kind  = "range"
min   = 0.0
max   = 24.0
curve = "lin"

[[saved]]
id    = "profile"
count = 64
```

- `n` is assigned from 1, in the order in which parameters first appear. The first order is: Bypass, what you chose in the frame, the product's parameters.
- A parameter that is removed from the product stays with `retired = true`. Its number is never used again.
- The VST3 id is a UUID (v5) of `plugin.id`, and the 4-character codes come from SHA-256. The AU type is `aufx`. This recipe never changes, because it would change the ids of released products.
- **Committed records are protected.** Before the commit you can change anything. In a folder without git, everything in the record at hand is protected.
- If `plugin.id`, `maker.code`, `kind`, `min`, `max`, `curve`, `k` or the order of steps differs from a protected record, `check` stops with C03. For steps, only adding at the end and renaming are accepted.
- Of `[[saved]]` (6.6), the `id` and the `count` are recorded. With another `count` than in a protected record, `check` stops with C03, because the numbers in saved songs could not be read. A row that is removed stays with `retired = true`, so its `id` does not come back with another `count`. A new name is a new row.
- Of `[[output]]` and `[[sidechain]]` (5.8), the order of the ids is recorded. What a protected record has must stay at the front, in the same order. Otherwise `check` stops with C03, because hosts save the place in the list, and saved songs would send another sound to each track.
- If the record has been edited by hand or deleted, it is put back to the committed numbers, and you are told.
- If a merge conflict is left in it, the tool stops and advises you to keep the record of the side that has been released. The next `check` assigns the missing numbers.
- When there is no other way, use `volund check --break`. It works only at an interactive terminal, after you type the name of the product.

## 5. Parameters

### 5.1 Curves

x is the host value (0 to 1), v the value.

| Name | Formula | Condition |
| --- | --- | --- |
| `lin` | v = min + x (max − min) | |
| `log` | v = min (max / min)^x | min > 0 |
| `skew` | v = min + (max − min) x^k | k > 0 |
| `symlog` | u = 2x − 1, v = sign(u) · max · ((1 + K)^\|u\| − 1) / K | min = −max. K is 2000 by default |
| `fader` | x = 0 is Off. Just to the right of 0 it is −100 dB, and at x = 0.25, 0.5, 0.75 and 1 it is −50, −20, 0 and +10 dB, with straight lines in between | dB only |

### 5.2 Handling of values

- A number that is not finite becomes the default. One outside the range becomes the nearest end.
- When a value is turned into text and that text back into a value, the display stays the same (check P06).
- The decimal point is always ".", whatever the language of the OS.

### 5.3 Parameters of the frame

| ID | Range | Default | Present when |
| --- | --- | --- | --- |
| `volund.bypass` | Off, On | Off | always |
| `volund.mix` | 0 to 100 % | 100 (or the value given, as in `mix = 35`) | `frame.mix` |
| `volund.output` | −24 to +24 dB | 0 | `frame.output` |
| `volund.autogain` | Off, On | Off | `frame.autogain` |
| `volund.delta` | Off, On | Off | `frame.delta` |

### 5.4 Measured values (`[[readout]]`)

They become meters at the top of the window. They are not in the host's parameter list, and they are not saved.

| `kind` | What it is | What the product does |
| --- | --- | --- |
| `input`, `output` | The sound entering and leaving the plugin (after the frame) | Nothing. Writing it down is enough |
| `change` | Both the sound entering and the sound leaving, to compare before and after | Nothing. Writing it down is enough |
| `gain-reduction` | How many dB are being turned down now, as a positive number | `b.show(&p.gr, db)`. The largest value within a grid of 32 samples is kept |
| `value` | A value the product decides | `b.show(&p.name, v)`. The last value within a grid is kept |

- Sound and values reach the window without any being skipped. Peaks and spectra are worked out on the window's side, so the DSP does not get heavier. While no window is open, nothing is copied.
- The audio thread never waits and never allocates memory. If the window stalls until more than 16,384 samples pile up (about 0.3 seconds at 48 kHz), the oldest part is lost.
- For `change`, the input waits for as many samples as the product is late (`latency()`) before the two are compared. A product that only delays shows no change.
- When sound comes from replay memory (8.3), the values shown are those from when that sound was computed.
- During rest (7.4) and Bypass, `gain-reduction` is 0 and `value` stays as it was. When the host stops the sound, it counts as silence after 0.1 seconds.
- A number that is not finite is thrown away.
- With a `gain-reduction`, CLAP hosts are told the amount too (draft extension `clap.gain-adjustment-metering/0`). If there are two or more, the first one is used.

### 5.5 Buttons (`[[action]]`)

For something that happens once per press, such as "listen and decide" or "clear". Anything with a state that stays, such as Off and On, is a parameter (`steps`).

```toml
[[action]]
id   = "learn"
name = "Learn"
help = "Listens for 2 seconds and sets Threshold"
```

The product asks about presses in `control()`. Hand a progress of 0 to 1 to `cx.show()`, and a line runs around the frame of the button.

```rust
if cx.pressed(&p.learn) {
    self.left = self.listen; // how long to listen, in samples
}
if self.left > 0 {
    cx.show(&p.learn, 1.0 - self.left as f32 / self.listen as f32);
}
```

- One press makes it `true` once, in `control()` at the start of the next grid cell. Presses in quick succession all arrive, one per grid cell.
- Parameters moved in the window before the press always arrive with it.
- Presses during rest (7.4), during Bypass and before the sound starts arrive when the product computes next.
- Without a progress it counts as 0 and there is no line. Run it up to 1 before you stop handing it over, and the user sees that it is done.
- A press is not saved, not automated and not reported to the host. Put results that should stay into a parameter with `cx.write()` or `b.write()` (7.5).
- After a press, the product stops returning sound from replay memory (8.3) and computes again, because what it learned may change the sound.
- It runs on the audio thread, so the rules in 6.5 apply. Do not allocate memory on a press.
- If the DAW makes a separate instance for an export, that one does not hear about presses.

### 5.6 Instruments and notes

With `synthesizer`, `sampler`, `drum` or `drum-machine` in `plugin.features`, the product is an instrument. It has no audio input; it receives notes and plays them.

```toml
[plugin]
features = ["synthesizer"]
```

The product receives notes in `note()` (6.3). Chords, handing over voices and the pedal are taken care of by the part `Voices` and by VOLUND.

```rust
fn note(&mut self, p: &Params, _: &Context, note: &Note) {
    if let Some(voice) = self.voices.play(note) {
        voice.set(p); // hand the settings to the voice that just started
    }
}
```

| `Note` | What it is |
| --- | --- |
| `key` | Number of the key. 60 is middle C |
| `on` | `true` when pressed, `false` when released |
| `force` | How hard it was pressed, or how fast it was released (0 to 1) |
| `channel` | MIDI channel (0 to 15) |
| `program` | Rust `Program` at the arrival of this note. Active `bank` and `pending` bank (0–16383), `number` (0–127), and `selected` indicating whether a Program Change has arrived |
| `hz()` | The pitch. The A above middle C (69) is 440 Hz |

For CLAP MIDI, AU MIDI and the standalone app, CC0 and CC32 set the high and low seven bits of the pending bank. Program Change commits that bank and the program. Events at the same sample follow input order. Capture the sound on press and match releases by channel and key. Selections still arrive during Bypass. An engine reset clears them to zero and unselected. These are performance events. The host saves them and replays the channel selections before the notes on reload or seek. VST3 note events alone carry no selection. With `audio.mpe = true` too, a selection counts only for its own channel. One sent for a whole hand, on channel 1 or 16, does not reach the notes of its fingers.

- `process()` is split exactly at the time of each note, and `note()` is called in between. The product need not care at which sample a note falls. At the start of a grid cell, it comes after `control()`.
- A release arrives once for each pressed key, and only for those. A key released while the sustain pedal is down counts as released when the pedal goes up. If a key is pressed again while it is held, it is released first.
- Read pitch bend and modulation with `b.bend(i)` and `b.wheel(i)` (6.2).
- While any key is held, there is no rest (7.4). `tail()` returns the time from releasing every key until the sound has fallen by 80 dB.
- When playback stops, the position in the song jumps or Bypass goes off, `reset()` is called and held keys are forgotten.
- It has one output. `[[output]]` adds more (5.8).
- The frame has only Bypass and Output. `frame.mix`, `frame.autogain`, `frame.delta` and `audio.sidechain` cannot be written for an instrument. During Bypass it is silent.
- An effect with `audio.midi_in = true` receives both audio and notes. While notes are held it does not rest, even if the input is silent.
- Products that receive notes do not use replay memory (8.3) yet.

**One note at a time.** With `audio.mpe = true`, the pitch, the pressure and the slide of a single note can change while it sounds. They arrive in `touch()`:

```rust
fn touch(&mut self, _: &Params, _: &Context, touch: &Touch) {
    self.voices.touch(touch); // goes on to Voice::touch(), in the latest voice of that key
}
```

| `Touch` | What it is |
| --- | --- |
| `key`, `channel` | Which note |
| `bend` | How far this note is bent, in semitones. It comes on top of `cx.bend()`, which is for all notes |
| `press` | How hard the finger presses now (0 to 1) |
| `slide` | How far it has slid along the key (−1 to 1) |

- All three are 0 while nothing is done. `Note` has the same three, with the values at the moment the note begins.
- They move without steps: a new value is reached in 5 ms. `touch()` is called once in every grid cell for each note that moves, before `control()`, also while a released note still rings.
- A note that rings is left the way it is once the same finger begins another note.
- Up to 32 notes are followed at the same time. When playback stops, the position jumps or Bypass goes off, everything is back at 0.

How it arrives in each format. The sound is the same to the last bit:

| | CLAP | VST3 | MIDI bytes, in every format |
| --- | --- | --- | --- |
| `bend` | Note expression, tuning | Note expression, tuning | Pitch bend on the channel of a finger |
| `press` | Note expression, pressure | Note expression with the number 100000, pressure of a key | Pressure of a key, pressure of a channel |
| `slide` | Note expression, brightness | Note expression, brightness | Controller 74 |

- In MIDI, an instrument that plays every finger on a channel of its own (MPE) says so first: on channel 1 or 16, with setting 6 (RPN), it gives the number of fingers. Before that, every channel is an ordinary one, and pitch bend is for the whole product with a range of 2 semitones.
- The pitch bend of a finger reaches 48 semitones, or as many as the instrument says with setting 0 (RPN), up to 96.
- In VST3 the host is told that moving sideways is the pitch, moving along the key is the slide, and pressing is the pressure.
- Not there yet: an instrument or a DAW that sends every finger on its own channel without saying so first is taken for an ordinary keyboard. A CLAP host is not told that the MIDI of MPE is understood (it can send note expressions instead), and an AU host is not told either. Volume, pan, vibrato and expression of a single note are not read, nor is the tuning that a VST3 host can give when a note begins.

**The pedals themselves.** VOLUND takes care of the sustain pedal, and it is either up or down. An instrument that needs to know more, such as a piano whose dampers come down slowly, writes `audio.pedals = true`. Then `note()` tells of a release when the finger leaves the key, whatever the pedals do, and what the feet do arrives in `pedal()`:

```rust
fn pedal(&mut self, _: &Params, _: &Context, pedal: &Pedal) {
    if pedal.kind == PedalKind::Sustain {
        self.damper = pedal.depth; // 0 is up, 1 is all the way down
    }
}
fn cut(&mut self, _: &Params, _: &Context, cut: &Cut) {
    self.strings.iter_mut().filter(|s| cut.hits(s.channel, s.key)).for_each(String::silence);
}
```

| `Pedal` | What it is |
| --- | --- |
| `kind` | `Sustain` (controller 64), `Sostenuto` (66) or `Soft` (67) |
| `depth` | How deep it is, 0 to 1, in the 128 steps of MIDI. A pedal that is only a switch counts as down from 0.5 |
| `channel` | MIDI channel (0 to 15) |

| `Cut` | What it is |
| --- | --- |
| `channel`, `key` | What has to be silent. `None` is all of them. `hits(channel, key)` says whether a note is meant |

- Everything comes at its exact sample and in the order of arrival, like a note. One release arrives for each pressed key, once. It is not told again when the pedal goes up.
- `pedal()` comes only when the depth changes. Resetting the controllers (121) brings the three pedals of that channel up.
- `cut()` comes for All Sound Off (120), and for a note that a CLAP host chokes, also when no key is down. What only rings has to stop too. The keys that are still down are released just before it. All Notes Off (123) releases the keys and is not a cut.
- When playback stops or the position jumps, all pedals are up. A pedal that moves during Bypass is not told until the product sounds again: after every `reset()`, the product is told which pedals are down.
- While the sustain or the sostenuto pedal is down, even a little, there is no rest (7.4).
- It is the same in CLAP (as MIDI), VST3 and AU, and in the standalone app. In VST3 the product gets two more hidden parameters per channel.
- It does not work yet together with `audio.midi_out` or in a `note-effect`.

### 5.7 Sending notes

With `audio.midi_out = true`, a product sends notes to the next instrument. With `note-effect` in `plugin.features` it does nothing else: notes come in, notes go out, and there is no sound. That is what an arpeggiator is (`volund new --template arpeggiator`).

```toml
[plugin]
features = ["note-effect"]
```

```rust
cx.send(&Note::on(60, 0.8)); // in note(): at the time of the note that came in. In control(): at the start of the grid cell
b.send(i, &Note::off(60));   // in process(): at sample i of this call
```

- `Note::on(key, force)` and `Note::off(key)` make a note on the first channel. `note.channel` can be changed, and so can everything else in a note that came in.
- VOLUND keeps track of what rings. A key that is pressed again is released first, and releasing one that does not ring says nothing. So the next instrument gets one release for each key it was told to press.
- When the product forgets, VOLUND releases what still rings: at `reset()` (playback stops, the position jumps, Bypass goes on or off), and when a value breaks or the product panics. `reset()` does not have to send anything, and cannot.
- During Bypass the keys go straight through, if the product receives notes.
- Pitch bend, modulation, the pressure of a channel, controller 74 and the settings (RPN) of the keyboard go on to the next instrument as they are. The pedal does not: a key held by the pedal counts as held until the pedal goes up (5.6), so its effect is already in the notes.
- While a note that was sent rings, there is no rest (7.4), and the product does not use replay memory (8.3).
- Keys above 127 and channels above 15 are not sent. If more than 1,024 messages come together in one grid cell, everything is released and the rest of the cell is not sent.
- Without `audio.midi_out`, `send()` stops the product with a message that says so.
- With `note-effect`, nobody hears what `process()` writes as sound, and the frame has only Bypass. `frame.mix`, `frame.output`, `frame.autogain`, `frame.delta` and `audio.sidechain` cannot be written, nor can `audio-effect` or the features of an instrument stand next to it. `midi_in` and `midi_out` are on without being written.

| | CLAP | VST3 | AU |
| --- | --- | --- | --- |
| Notes | Note events | Events of an output bus | MIDI for the host |
| Pitch bend and the others | MIDI events | MIDI controllers of the output bus | MIDI for the host |
| What a `note-effect` is | A note effect without audio | An instrument whose output is silent, because VST3 has no kind for it | A MIDI processor (`aumi`) whose output is silent |

- Where the notes go is up to the DAW. In many of them you choose the product as the MIDI input of the track with the instrument.
- Not there yet: the pitch, pressure and slide of a single note cannot be sent, and a product that runs as a program (chapter 25) cannot send notes, so `"app"` cannot be used with `note-effect`.

### 5.8 More outputs and side-chains

An instrument can have up to 15 more outputs, so that each drum goes to a track of its own in the DAW (`volund new --template drums`). An effect can have up to 3 more side-chains.

```toml
[[output]]          # only for an instrument
id   = "snare"
name = "Snare"      # the DAW shows it
```

```rust
for i in 0..b.frames() {
    b.add(i, self.room.next());                 // the main output
    b.add_to(&p.snare, i, self.snare.next());   // [left, right]
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/outputs-en-dark.svg">
  <img src="images/figures/outputs-en-light.svg" width="760" alt="A product plays a kick, a snare and a hat, each with add_to(). The DAW has opened the outputs of the kick and the snare, so these two go to tracks of their own. The output of the hat is switched off, so its sound goes to the main output instead. No sound is lost.">
</picture>

| You write | What it does |
| --- | --- |
| `b.add(i, [l, r])` | Adds sound to the main output at sample `i`. In mono, only the left is used |
| `b.add_to(&p.snare, i, [l, r])` | Adds sound to another output. If the host has that one switched off, it goes to the main output |
| `b.out(&p.snare, c)` | The sound of another output, as `&mut [f32]`. `None` if the host has it switched off, and for the second channel in mono |
| `b.key(&p.bass, c)` | A side-chain after the first one, as `&[f32]`. `None` if nothing is connected |
| `b.key_both(&p.bass, i)` | Left and right of it at sample `i`. In mono, the same sound for both. `None` if nothing is connected |

- In a product with `[[output]]`, every output starts silent, the main one too. So `add()` is enough. `b.put()` replaces what is on the main one.
- Most hosts open only the main output until the user asks for more. Use `add_to()`, and nothing is lost. With `b.out()`, the product has to put the sound somewhere else itself when it gets `None` (check S24).
- A meter in the window with `kind = "output"` (5.4) shows the sum of all outputs.
- Output and Bypass of the frame act on all outputs alike. If a value breaks or the product panics, all of them are silent.
- All of them have as many channels as the main output. A host that wants something else is refused.
- The first side-chain still comes with `audio.sidechain = true` and is read with `b.side(c)`. `[[sidechain]]` adds the second and later ones, with the same two items, `id` and `name`:

```toml
[audio]
sidechain = true

[[sidechain]]
id   = "bass"
name = "Bass"
```

- **Hosts save the place in the list, not the name.** After a release, add new ones at the end, and keep the ones you no longer use. `volund.lock` records the order, and `check` stops another one with C03.
- Products with `[[sidechain]]` do not use the replay memory (8.3).
- `listen`, `repeat`, the songs of earlier versions (S14) and the program without a DAW (chapter 25) hear the product as a host with one output does: everything is on the main one.

| | CLAP | VST3 | AU |
| --- | --- | --- | --- |
| At first | All are on | Only the main output is on | A host takes the sound of each output by itself |
| When one counts as switched off | The host switches it off, or gives no place for its sound | The same | The host did not take it in the block before |

In an AU, the host does not say which outputs it is going to take. So when it begins to take one, the sound of that one is still on the main output for the first block. When it stops taking one, what was meant for it in the next block is not heard.

## 6. The Rust API

### 6.1 Example (all of the DSP)

```rust
//! Pushes the input into distortion and rounds off the highs. The frame takes care of Mix, Output and Bypass

#![forbid(unsafe_code)]

use std::f32::consts::TAU;
use volund::prelude::*;

volund::params!(); // generated from volund.toml: Params, and the type of the steps (Shape)

#[derive(Default)]
struct FirstBlade {
    a: f32,
    z: [f32; 2],
}

impl Effect for FirstBlade {
    type Params = Params;

    fn reset(&mut self) {
        self.z = [0.0; 2];
    }

    /// Once every 32 samples. Coefficients are computed here
    fn control(&mut self, p: &Params, cx: &Context) {
        self.a = 1.0 - (-TAU * p.tone.now() / cx.rate()).exp();
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        let hard = p.shape == Shape::Hard;
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                let x = x[i] * p.drive.gain(i);
                let bent = if hard { x.clamp(-1.0, 1.0) } else { x.tanh() };
                self.z[c] += self.a * (bent - self.z[c]);
                y[i] = self.z[c];
            }
        }
    }
}

volund::plugin!(FirstBlade);
```

Product code needs no `unsafe`. The template starts with `#![forbid(unsafe_code)]`.

### 6.2 Code made by the tool

`forge` makes the parameter types in `build/volund.rs`, and `volund::params!()` brings them in. People do not edit that file.

```rust
pub struct Params {
    pub drive: volund::Level,
    pub tone: volund::Range,
    pub shape: volund::Choice<Shape>,
}

pub enum Shape {
    Soft,
    Hard,
}
```

Parameters in dB become `Level`, other continuous ones `Range`, and stepped ones `Choice`. A table with numbers, ranges, names and so on follows. If you change `volund.toml` and do not run `forge`, compilation stops.

| You write | You get |
| --- | --- |
| `p.drive.at(i)` | The value at sample i of this call, on its smooth way to the target. `i` runs from 0 to `frames() - 1` |
| `p.drive.gain(i)` | The same value as a gain. Faster than `gain(p.drive.at(i))`. Only for parameters with `unit = "dB"` (elsewhere it is a compile error) |
| `p.tone.now()` | The value at the start of this grid cell (on its way) |
| `p.tone.target()` | The value the knob points to |
| `p.shape == Shape::Hard`, `p.shape.now()` | The current step. It does not change in the middle of a grid cell |
| `p.drive.changed()` | Whether it changed since the last `control()` |

Also available inside a product (`control()` receives `cx`, `process()` receives `b`):

| You write | What it does |
| --- | --- |
| `cx.rate()`, `b.rate()` | Sample rate (`f32`) |
| `cx.transport()`, `b.transport()` | Tempo and position of the song, as of the start of the grid cell. What the host does not tell is 0 (4/4 for the time signature) |
| `cx.grid()` | The number of the current grid cell. During playback it is counted from the start of the song; while stopped, from when the audio started to run. If movement and random numbers depend on it, the same place sounds the same wherever playback starts |
| `cx.write(&p.drive, v)`, `b.write(…)` | The product decides a value itself and has the host record it (for learn buttons and the like; 7.5) |
| `cx.keep(&p.profile, &numbers)`, `b.keep(…)` | Changes numbers that are saved with the product and are not a knob (`[[saved]]`, 6.6) |
| `b.show(&p.gr, v)`, `cx.show(…)` | Hands a measured value to a meter in the window (5.4). For a button, hands over a progress of 0 to 1 |
| `cx.pressed(&p.learn)` | Whether a button in the window was pressed (5.5) |
| `b.bend(i)`, `cx.bend()` | Pitch bend, −2 to +2 semitones (5.6) |
| `b.wheel(i)`, `cx.wheel()` | Modulation wheel, 0 to 1 |
| `cx.send(&note)`, `b.send(i, &note)` | Sends a note, with `audio.midi_out` (5.7) |
| `gain(dB)` | Turns dB into a gain. From −120 to +60 dB the error is below one part in a million (measured) |

### 6.3 Functions you write

Only `type Params = Params;` and `process()` are required. `p` is always `&Params`.

| Function | When it is called | Thread |
| --- | --- | --- |
| `prepare(&mut self, p, s: &Setup)` | Before the sound starts, when the sample rate and so on are known. Storage for audio state is handed out here as well. `reset()` always follows | main |
| `reset(&mut self)` | After `prepare()`, on stop, on a jump, and when returning from rest (7.4) or replay (8.3). Clears all audio state, so that it is the same as a new instance | audio; main after `prepare()` |
| `control(&mut self, p, cx: &Context)` | Once at the start of a grid cell, and once more right before `reset()` (not always when returning from a fault or from replay), so that `tail()` and `memory()` answer for the current settings from the beginning | audio; main after `prepare()` |
| `note(&mut self, p, cx: &Context, note: &Note)` | At the time of a note (5.6). Does nothing by default | audio |
| `touch(&mut self, p, cx: &Context, touch: &Touch)` | When a finger moves on its key, with `audio.mpe` (5.6). At most once in a grid cell for each note, before `control()`. Does nothing by default | audio |
| `pedal(&mut self, p, cx: &Context, pedal: &Pedal)` | When a pedal moves, with `audio.pedals` (5.6). At its time, in order with the notes, and right after `reset()` for every pedal that is down. Does nothing by default | audio |
| `cut(&mut self, p, cx: &Context, cut: &Cut)` | When everything has to be silent at once, with `audio.pedals` (5.6). Does nothing by default | audio |
| `process(&mut self, p, b: &mut Block)` | One or more times within a grid cell. `frames()` is 1 to 32 | audio |
| `latency(&self, p) -> usize` | After `prepare()`. Returns the number of samples. Default 0 | main |
| `tail(&self, p) -> f64` | Returns the seconds until the sound falls by 80 dB after the input stops. Default 0.1. If it never ends, `f64::INFINITY` | audio; main after `prepare()` |
| `memory(&self, p) -> f64` | How many seconds back the sound still affects the sound now (down to −120 dB). Default 1.5 times `tail()`. It may change with the parameters | audio |
| `history(&self, p) -> Option<usize>` | How many samples back the input can still change the sound now, even by one bit, with `latency()` in it (8.4). It has to hold wherever the knobs are turned while it plays and at every tempo, so it is the longest one; `p` is for the knobs that ask for a restart. Default `None`: not promised | main |

What `Setup` contains:

| Name | Meaning |
| --- | --- |
| `rate`, `channels` | Sample rate and number of channels |
| `offline` | Whether this is an offline export |
| `live` | Whether the recording switch is on. While it is `true`, `latency()` returns 0 |
| `buffer::<T>(n)` | Storage for audio state (`Buffer<T>`, used as a slice). It starts at 0. It uses no memory until it is touched. If there is not enough, `prepare()` ends there and the host is told that the product cannot start |

What `Block` contains:

| Name | Meaning |
| --- | --- |
| `frames()`, `channels()` | Length (1 to 32) and number of channels (1 or 2) |
| `io(c)` | Input and output of channel `c`. Both are `frames()` long and never the same memory. For only one of them, `input(c)` or `output(c)` |
| `both(i)`, `put(i, [l, r])` | Read and write left and right of sample `i` together, for the DSP parts that take both at once. In mono, reading gives the same sound twice and writing uses only the left |
| `stereo()` | Input and output of left and right together. `None` in mono |
| `side(c)` | The side-chain. `None` if the product has none or the host has switched it off. It always comes with `channels()` channels: with a stereo main signal and a mono key, both get the same sound; with a mono main signal and a stereo key, you get the average of left and right. For more than one, 5.8 |
| `side_both(i)` | Left and right of sample `i` of the side-chain. `None` if nothing is connected |
| `offset()` | Where in the grid cell this call starts (0 to 31). One cell arrives in pieces, split where the host's blocks end. To move in a straight line within the cell to a value set in `control()`, use the position `(offset() + i) / 32` |

- Some hosts pass silence rather than `None` when nothing is connected. Give a product with an external key a parameter that says whether to use it. A product that falls back to its own input on `None` does nothing in those hosts (check S12 finds this).
- A product that sounds without any input returns `f64::INFINITY` from `tail()`. Otherwise it rests during silence (7.4).
- `tail()` is read after `prepare()` and `reset()`, and at the start of a grid cell in which a parameter or the tempo changed.
- A product whose `latency()` is longer than 10 seconds does not start.

### 6.4 Panics and compiler settings

In Rust, mistakes such as reading past the end of an array become panics.

| What happened | What VOLUND does |
| --- | --- |
| A panic during creation or `prepare()`, or not enough memory | Catches it and tells the host "cannot create" or "cannot start". The reason is recorded |
| A panic in the middle of the DSP | Catches it, goes silent and stops. It sounds again when the host starts it again. The DAW does not crash. `temper` shows the line and the reason |
| `panic = "abort"` is set | A compile error, because such a panic cannot be caught and takes the DAW down with it |

### 6.5 Thread rules

- Functions on the audio thread do not allocate or free memory, take locks, touch files or print. Checks R01 and R02 watch for this.
- `prepare()` is never called at the same time as the functions of the audio thread.
- Audio state lives in the storage handed out by `buffer`, or in numbers and arrays in the struct. If you use a `Vec`, decide its size in `prepare()`.
- After `reset()`, sound from the past may be passed in again (8.3). Do not let the sound depend on a clock or on variables shared with another instance.
- Saving and loading happen on the main thread without stopping the sound. Data held by the DSP is therefore passed with the parts below.

### 6.6 Parts for passing data

The [Library Player](../examples/gm/sampler) example registers SF2 and WAV files with the separate `shelf` tool. It reads up to 128 files during preparation. Pressing `Use slot` stores the selected sound identity in `[[saved]]`. Playback never opens a file.

An SF2 voice can start inside its loop. The return point stays within the sample and the loop end is checked. After adding the preset adjustment to the instrument scale, limit the pitch step to 0–1200 cents per key.

`Job<In, Out>` does heavy computing in the background, such as designing a long filter when a knob moves. `In` is the question (the values the answer depends on, `Copy` and `PartialEq`), `Out` the answer, of any size.

```rust
#[derive(Default)]
struct Sample { kernel: Job<Shape, Vec<f32>>, /* … */ }

fn prepare(&mut self, p: &Params, s: &Setup) {
    self.kernel.start(s, Shape::of(p), |shape| shape.design());
}
fn control(&mut self, p: &Params, cx: &Context) {
    self.kernel.ask(cx, Shape::of(p)); // once in every control(). The same question again costs nothing
}
fn process(&mut self, _: &Params, b: &mut Block) {
    let (new, old, mix) = (self.kernel.now(), self.kernel.before(), self.kernel.mix(b));
    // compute y with new. If there is an old one, also with that, and go over: old + (y - old) * mix.at(i)
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/job-en-dark.svg">
  <img alt="Heavy computing runs in the background, its answer arrives after 20 ms, and the sound goes over to it in 20 ms" src="images/figures/job-en-light.svg">
</picture>

| Item | Rules |
| --- | --- |
| The first answer | `start()` computes it on the spot, inside `prepare()`. So there always is an answer |
| When an answer arrives | 20 ms after the question, counted in whole grid cells. If the computing takes longer, at the first `ask()` after it is done. `ask()` returns `true` then |
| Questions that come meanwhile | Only one is computed at a time. After that, the latest question is next, and the ones in between are left out |
| Going over | `mix(b)` goes from 0 to 1 in a straight line over 20 ms, and `before()` is `None` once it is over. While a knob keeps moving, each change ends just as the next begins |
| During a bounce | The product waits for the answer when it is due, so it always arrives after 20 ms and the result is the same every time. `temper` waits as well |
| After `reset()` | During a bounce, the answer to the question of that moment is there at once. In playback, the sound starts with the answer it has |
| The audio thread | Never waits, and never allocates or frees memory. Old answers are thrown away in the background |
| The background | One thread for each `Job`. It sleeps while there is no question. When the product ends or starts again, it finishes the answer it is working on, and the main thread waits for that |
| `work` | The same question must give the same answer. It may allocate memory and keep buffers of its own. If it panics, the product stops as after a panic in `process()` |
| Replay memory | Products with a `Job` do not use it (8.3), because the sound does not decide when an answer arrives |

`[[saved]]` is a row of numbers that is saved with the product and is not a knob: the noise profile that a Learn button heard, for example. Up to 8 of them, each with up to 4,096 numbers.

```toml
[[saved]]
id = "profile"
count = 64
default = 0.0
```

```rust
fn control(&mut self, p: &Params, cx: &Context) {
    if self.has_heard_enough {
        cx.keep(&p.profile, &self.heard); // &[f32; 64]
    }
    if p.profile.changed() {
        self.design(p.profile.now());
    }
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/saved-en-dark.svg">
  <img alt="What the product keeps is there from the next grid cell and goes into the project, and what an opened project or a chosen sound holds is there from the next grid cell" src="images/figures/saved-en-light.svg">
</picture>

| Item | Rules |
| --- | --- |
| Reading | `p.profile.now()` is `&[f32; 64]`. It does not change in the middle of a grid cell. In `prepare()` it is there too |
| `p.profile.changed()` | Whether the numbers differ from those at the last `control()`: the product kept them, or a project was opened. Also `true` the first time after `reset()` |
| Writing | `cx.keep(&p.profile, &numbers)`, or `b.keep(…)` in `process()`. It takes effect from the next grid cell. When called more than once in a grid cell, the last one counts |
| NaN and ∞ | That number stays as it was |
| `reset()`, stopping, another sample rate | The numbers stay, as the values of the knobs do |
| Opening a project | The knobs and these numbers change together. What the product was about to keep at that moment is dropped |
| When a new version has another `count` (only after `volund check --break`, chapter 4), or a row is new | The numbers of that `id` become the default. An `id` the product no longer has is skipped |
| Choosing a sound (chapter 10) | Only the rows with `preset = true` change, from the next grid cell, and what the product was about to keep in them at that moment is dropped. The knobs glide as when they are turned by hand. They go by way of the host, so they can arrive a block or so before or after the numbers |
| Telling the host | The project counts as changed, so that the host asks before closing it (`mark_dirty` in CLAP, `setDirty` in VST3. AU has nothing for it) |
| Presets | A row goes into them only with `preset = true` (10.1). Write it for what belongs to the sound, such as which recording an instrument plays. Leave it out for what belongs to the song, such as the noise in one recording: otherwise choosing a sound would throw it away |
| Automation, undo | Not part of them. Use a parameter and `write()` for a value that the user should see, record or turn |
| The audio thread | Never waits, and never allocates or frees memory |
| Replay memory | Products with `[[saved]]` do not use it (8.3) |

`[[file]]` is a file that the user chooses in the window: the recording that a sampler plays, or an impulse response. Up to 8 of them. Each needs a `[[place]]` with `look = "file"` (11.2), because there is no other way to choose one.

```toml
[[file]]
id     = "sample"
name   = "Sample"
max_mb = 64

[[place]]
look = "file"
file = "sample"
at   = [28, 62]
```

```rust
fn note(&mut self, p: &Params, cx: &Context, note: &Note) {
    if let Some(key) = self.keys.play(note) {
        key.wave = p.sample.now().cloned(); // it points to the recording, and copies nothing
    }
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/files-en-dark.svg">
  <img src="images/figures/files-en-light.svg" width="760" alt="What a project holds of a file is its place, its length and its SHA-256. A thread behind the sound reads the file and compares. The same contents: the waveform is shown and it plays. Other contents: silent until the user says that it is meant. Not there: silent until the user shows where it is. A note that already sounds keeps the recording it began with">
</picture>

| Item | Rules |
| --- | --- |
| What can be read | WAV with 1 or 2 channels: 16, 24 or 32 bits, or floating point with 32 or 64. Up to `max_mb`. Anything else is refused, and the window says why |
| Reading | `p.sample.now()` is `Option<&Wave>`. `None` if nothing was chosen, and if it is missing, has changed or cannot be read. While another one is being read, it stays the one before. After opening another project it is `None` until the file has been read. It does not change in the middle of a grid cell. In `prepare()` it is there too |
| `p.sample.changed()` | Whether it is another one than at the last `control()`. Also `true` the first time after `reset()` |
| `Wave` | `rate()` is the sample rate of the recording, which may differ from that of the host: VOLUND does not convert it. `len()`, `channels()`, `channel(c)` give the samples, and `at(place)` left and right between two samples. It does not take the highs away when a recording is played much higher than it is |
| Keeping it | `cloned()` costs nothing and can be done on the audio thread. A voice that keeps one ends with the recording it began with. Let go of it when the note has ended |
| In the project | Where the file is, its length and its SHA-256. **The sound itself is not in it**: whoever takes the project to another computer takes the file along |
| The file is not there any more | Silent, and the window says so. Choosing it in its new place puts everything right |
| Its contents are not those it was saved with | Silent, until the user presses "Use it anyway" or chooses another |
| When a project is opened | The sound starts after all files have been read, so a bounce has them from its first sample. If the sound is running already, it is silent until then |
| Telling the host | The project counts as changed when a file was chosen, and again when it has been read if it was saved in between (`mark_dirty` in CLAP, `setDirty` in VST3. AU has nothing for it) |
| Another `id` in a new version | A file is found by its `id`, and `volund.lock` does not record it. With another one, opened projects have no file there |
| Presets, A and B, undo | A file is not part of them. Choosing a sound leaves the file as it is |
| The audio thread | Never waits for a file, and never frees the memory of one |
| Replay memory | Products with a `[[file]]` do not use it (8.3) |
| `volund temper`, `volund listen` | They put a recording of their own into every file, 4 seconds of the middle C, so that there is something to hear |
| Sound written in another language | Not possible yet. `volund check` stops it |

### 6.7 Math functions

Use the f32 and f64 functions of the standard library, such as `sin`, `exp` and `powf`, as usual. What runs underneath is not the OS's version but VOLUND's. The answers are bit-identical on every OS and CPU.

| Function | Answer |
| --- | --- |
| `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`, `exp`, `exp2`, `exp_m1`, `ln`, `log2`, `log10`, `ln_1p`, `cbrt`, `hypot`, `mul_add` in f32, and 10 to the power of x | The value closest to the mathematical answer |
| `powf` and `atan2` in f32 | The same, but there are too many pairs of inputs to test them all (0 differences in 100 million random pairs) |
| Functions of the same names in f64 | The closest value or the one next to it |
| `powi`, and `powf` with whole numbers from −64 to 64 | Repeated multiplication. `x * x * x`, `x.powi(3)` and `x.powf(3.0)` all give the same answer |
| `asinh`, `acosh`, `atanh`, `log` (with a chosen base) | Depending on the Rust version, the value comes from a formula in the standard library. The last digit can differ from the mathematical answer |

- The only differences left are the sign of 0, the contents of NaN, and numbers smaller than the smallest normal f32 (about 1.2 × 10 to the power of −38). None of them reach the sound.
- With another version of Rust, formulas in the standard library may change, and with them the last digit.
- Product code breaks this if the sound depends on approximate CPU instructions (`std::arch`), the iteration order of a `HashMap`, branches on the OS or CPU, the time of day and so on.
- If a product directly calls, by its C name, a math function that VOLUND does not have, `forge` stops instead of linking it. With `build.linker = "system"` it does not stop, and the OS's version is used.

### 6.8 DSP parts

`volund::dsp`: parts for filters, distortion, level, reverb, modulation and measurement. The list, how to use them and what has been verified are in [DSP parts](parts.md). You are free to use them or not; what you do not use is not in the plugin.

| Promise | Content |
| --- | --- |
| Shape | They live in the product's struct and are used through `prepare()`, `reset()`, their settings and `next()`. One part holds both left and right |
| `trait Part` | Every part has `reset()`, `latency()`, `tail()` and `memory()`. The last 3 are worked out from the current settings and can be returned as they are from the functions in 6.3 |
| Allocation | They take their memory in `prepare()` and allocate nowhere else |
| Position | Movement and random numbers depend on `cx.grid()`. The same place always sounds the same |
| Recording switch | With `Setup::live`, `latency()` is 0 (8.2) |
| Extreme values | Settings are brought into their range before use. NaN counts as the lowest value |

### 6.9 The sound in another language

The DSP can be written in any language that can make C functions: C, C++, Zig and others. VOLUND itself stays the same: knobs, saving, bypass, the window, the formats and the checks need no code in that language.

`volund new NAME --core c` (or `cpp`, `zig`) makes a product to start from. It differs from a product in Rust in 4 places:

| File | Content |
| --- | --- |
| `volund.toml` | `core = "c"` under `[build]` |
| `src/lib.rs` | One line: `volund::core!();`. It takes the place of `volund::params!()` and `volund::plugin!()` |
| `src/core.c` | The DSP |
| `build.rs` | Runs the compiler of that language. Cargo runs it before the product. It is yours to change: more files, other flags, a library made elsewhere |

`forge` writes `build/core.h` from `volund.toml`. It holds the types below, and one member of `core_params` for each parameter and each `[[saved]]`. People do not edit it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/core-en-dark.svg">
  <img src="images/figures/core-en-light.svg" width="760" alt="volund.toml becomes core.h, which the other language reads, and volund.rs, which VOLUND reads. Both hold the same number. The sound goes through VOLUND and on to your functions. If the numbers differ, the product does not start and says why">
</picture>


```c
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

/* Once every 32 samples. Coefficients are computed here */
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
```

`volund_core_entry()` returns the table of your functions. They are the ones in 6.3, called at the same times and on the same threads. `header`, `create`, `destroy` and `process` are required. What you leave out is NULL and does what the table in 6.3 says for the default.

| Function | What differs from Rust |
| --- | --- |
| `create()`, `destroy(it)` | Make and free the state. NULL from `create()` means that there is not enough memory |
| `prepare(it, p, s)` | Allocate here. `false` means that there is not enough memory |
| `reset`, `control`, `note`, `touch`, `pedal`, `cut`, `process`, `latency`, `tail`, `memory` | The same |

| You write | What it is |
| --- | --- |
| `p->drive.at[i]`, `p->drive.gain[i]` | The value at sample `i`, only inside `process()`. `gain` is NULL unless `unit = "dB"` |
| `p->tone.now`, `p->tone.target`, `p->tone.changed` | As in 6.2 |
| `p->shape.step == SHAPE_HARD` | The current step. A step whose name has no letters or digits of ASCII is numbered: `SHAPE_2` |
| `b->input[c][i]`, `b->output[c][i]`, `b->side[c]` | Input, output and side-chain. A channel that does not exist, and a side-chain with nothing connected, is NULL |
| `volund_add(b, i, l, r)`, `volund_add_to(b, OUTPUT_SNARE, i, l, r)` | Adds sound to the main output, or to another one (5.8) |
| `volund_output(b, OUTPUT_SNARE, c)`, `volund_key(b, SIDECHAIN_BASS, c)` | The sound of another output, and of a side-chain after the first one (5.8). NULL where Rust has `None` |
| `b->frames`, `b->channels`, `b->offset`, `b->cx` | As in 6.3 |
| `volund_transport_of(cx)`, `volund_grid_of(cx)`, `volund_bend_of(cx, i)`, `volund_wheel_of(cx, i)` | As in 6.2 |
| `volund_show(cx, SHOW_GR, x)` | A value for a meter in the window (5.4) |
| `volund_pressed(cx, BUTTON_LEARN)`, `volund_progress(cx, BUTTON_LEARN, x)` | A button in the window (5.5) |
| `volund_write(cx, &p->drive, x)` | The product decides a value itself (7.5) |
| `volund_send(cx, &note)`, `volund_send_at(b, i, &note)` | Sends a note (5.7), with `on`, `key`, `channel` and `force`. The second one at sample `i` of the block |
| `p->profile.now[k]`, `p->profile.changed`, `PROFILE_COUNT` | The numbers of a `[[saved]]` (6.6): what they are now, whether they changed, how many there are |
| `volund_keep(cx, &p->profile, x)` | Changes all of them. `x` points to `PROFILE_COUNT` numbers |

- What a compiler guarantees in Rust is up to you here. If the code reads outside its memory, the DAW can go down with it. C++ exceptions must not leave your functions.
- `it` moves between threads, but only one of them uses it at a time.
- `sinf`, `expf`, `powf` and the other math functions (6.7) are those of VOLUND, so C, C++ and Rust give the same sound on every OS. This holds with `build.linker = "volund"`. Math that the language brings itself, such as that of the Zig standard library, is outside this promise.
- `volund_core` begins with the number of the header it was compiled with. If `volund.toml` changed and the core was not compiled again, the product does not start and says so, rather than reading the wrong knobs.
- `forge --target` works when the compiler can build for that system. The `build.rs` of the template uses `zig cc` for that, because it brings the headers of every system.
- Not yet available outside Rust: background work with a `Job` (6.6).
- A core that needs the standard library of C++, or other functions that `linker = "volund"` does not know, sets `build.linker = "system"` (chapter 13).
- The checks see the core from the outside, the same as one in Rust: allocations on the audio thread (R01), the sound at other block sizes (S01), what remains after `reset()` (S05) and so on.

The parts of `volund::dsp` (filters, reverb and so on; see [parts.md](parts.md)) are at hand here too. `build/core.h` includes `build/volund.h`, the header of chapter 24, which says what each function does. There is nothing to install or link, and a part that is not used takes no room in the plugin.

```c
static bool prepare(core *it, const core_params *p, const volund_setup *s) {
    (void)p;
    drop_parts(it); /* it can be called again, with another sample rate */
    it->cut = volund_ladder_new(s);
    it->wide = volund_chorus_new(s);
    it->sway = volund_lfo_new(s);
    volund_lfo_shape(it->sway, VOLUND_SINE, 0.25f);
    return it->cut && it->wide && it->sway;
}

static void control(core *it, const core_params *p, const volund_context *cx) {
    volund_ladder_set(it->cut, p->tone.now, 0.4f);
    volund_chorus_set(it->wide, 0.7f, 9.0f, 3.0f, 0.2f, 2);
    volund_follow(it->wide, cx);
    volund_lfo_beats(it->sway, 1.5f);
    volund_follow(it->sway, cx);
}
```

| Where | What to call |
| --- | --- |
| `prepare()` | `volund_free()` for the part from before, then `volund_ladder_new(s)`. NULL means that there is not enough memory |
| `destroy()` | `volund_free(part)`. NULL is fine |
| `reset()` | `volund_reset(part)` |
| `control()` | The settings. For a part that moves with the song, `volund_follow(part, cx)` after them, every time. It says where in the song this cell is |
| `process()` | `volund_ladder_run(it->cut, in, out, b->frames)`. `in` and `out` can both be `b->output` |
| `latency()`, `tail()`, `memory()` | `volund_latency(part)` in samples, `volund_tail(part)` and `volund_memory(part)` in seconds. For several in a row, add them up |

- The sound is the same as with the parts in Rust, down to the bit.
- `volund_follow()` takes the place of `volund_at()` and `volund_play()` of chapter 24, which are for programs without VOLUND around them. The parts it is for are the ones that take `cx` in Rust. For the others it does nothing.
- `Voices` is for Rust only. The envelope and the oscillator inside a voice are available, and `note()` tells which keys are held.

## 7. Order of processing

### 7.1 One block, step by step

1. NaN and ∞ in the input become 0.
2. Parameter changes are received. Each takes effect at the first grid cell at or after its time.
3. If the replay memory has the same thing, it is returned instead of doing 4 and 5 (8.3).
4. At the start of a grid cell, `control()` is called.
5. `process()` is called up to the end of the grid cell or the block.
6. The frame is applied (8.1).
7. If the output contains NaN or ∞, the rest of that grid cell is made silent, `reset()` is called and it is recorded. At the start of the next cell all parameters are reported as changed, and the product starts again from an empty state.

The grid is counted every 32 samples from the start of the song, so that the same place is computed with the same division however often it is played.

| Situation | Where the grid starts |
| --- | --- |
| Playing, and the host gives the position in samples (VST3, CLAP, AU, AAX) | At multiples of 32 counted from the start of the song. On a jump, one cell also starts where the jump lands |
| Stopped, or a host that gives no position | Every 32 samples from where the sound began |
| The host's position is off by less than one grid cell | Taken as a rounding error. The count simply goes on |
| The position jumps twice in a row | Not trusted. The count goes on until the position moves normally |

### 7.2 Smoothing

| How the parameter moves | How it is joined |
| --- | --- |
| A sudden change (moved in the window, or a single point arrived) | The value is the average of the targets over the past `smooth_ms`. For a single change, that is a straight line that reaches the target in `smooth_ms`. The delay is half of `smooth_ms` on average |
| The host sent a line (between points in VST3, a scheduled ramp in AU) | It is followed as it is. The delay is one grid cell (0.7 ms at 48 kHz) |
| A line, but faster than crossing the full range in `smooth_ms` | Treated as a sudden change |
| No sudden change has come for `smooth_ms` | The length of the average shrinks step by step, until it is following lines again |
| After loading and after `reset()` | The value is the target at once |

- Within a grid cell the value moves in a straight line. It counts as a line when the same slope has lasted longer than half a grid cell.
- The sound is the same however the blocks are divided, and the value never leaves the range of the values it has been given so far.
- Movement further back than 3 times `smooth_ms` leaves no trace in the current value. Replay (8.3) relies on this.

In VST3, the points that arrive in one block are joined with straight lines, as VST3 prescribes, and the value at the start of each grid cell is read from them. A host that keeps to the rules also puts a point at the last sample of the block for as long as the movement lasts. When there is no point at the end of the previous block, none at the end of this one, and the value already differs at the first point, there is no telling how it got there. It is then treated as a sudden change at the time of the point (points that come from a MIDI controller, for example).

### 7.3 Settings that change the latency

When a parameter with `restart = true` changes, the host is asked to stop and start again. Until then, the product plays with the previous setting.

| Format | How it asks |
| --- | --- |
| CLAP | `request_restart()` |
| VST3 | `restartComponent(kLatencyChanged)`. Hosts that only read the latency again without restarting are then asked once more with `kReloadComponent` added (Ardour 8.4 and Carla 2.5 on Linux restart with this) |
| AU | There is no way to ask, so it restarts itself inside. If a parameter changed it, this happens when the main thread is free. If loading saved data or the mark for an offline render changed it, it happens on the spot. The blocks in between are silent. When done, it reports the new latency |
| AAX | VOLUND's additions do the restart (stage 3) |

- A host that does not respond is asked again at the next change.
- In VST3, only the main thread can ask, and when it is called is up to the host. If automation changed such a parameter, there might never be a chance to ask, so parameters with `restart = true` cannot be automated.
- Once swapping (stage 5) works, this will change to rebuilding inside and moving over, without asking the host.

### 7.4 Resting

| Situation | What happens |
| --- | --- |
| The input and the side-chain have been silent for `memory()` seconds plus the latency | The product is not called and silence is output. CLAP, VST3 and AU hosts are told that the output is silent |
| A parameter moved while resting | It moves on at the usual speed. The sound is the same as if there had been no rest |
| Sound returns | `reset()` is called and processing starts from `control()`. If it returns in the middle of a grid cell, processing goes back to the start of that cell |
| Bypass is on | The product is not called, and the dry signal with the latency compensated is output. On return, `reset()` is called and the dry signal is output until enough samples to cover the latency have gathered |
| `memory()` is 3,600 seconds or more | There is no rest |

### 7.5 Values the product decides

A value written with `cx.write(&p.drive, v)` takes effect at the start of the next grid cell. The host is told "movement starts, value, movement ends" with the time at which it takes effect, so when the recorded automation is played back, the change happens at the same place.

- If the parameter already has that value, nothing is sent.
- If the host has no room for all of it, the rest is sent in the next block.
- In VST3 the main thread sends the same thing as well, so that it is recorded as automation.
- Write only when the user has asked for it, with a button for example. A product that writes without being asked fails the official CLAP validator.

## 8. The frame

### 8.1 Order

The order is: input → the product → Auto gain → Mix → Output → Delta → Bypass

- The dry signal for Mix, Delta and Bypass is delayed by the product's latency so that both line up.
- Auto gain compares the loudness of the last 3 seconds and follows within ±18 dB, taking 2 seconds. Below −60 LUFS it does not move (the same values as in the code base VOLUND grew out of).
- Bypass switches over in 10 ms. It does not change the latency. When leaving full Bypass, the fade back starts after the latency rounded up to whole grid cells, even if no other control moves. With zero latency it starts immediately.

### 8.2 The recording switch

| Item | Rules |
| --- | --- |
| Reach | Every plugin made with VOLUND in the same DAW process, even from different makers |
| When it switches | While playback is stopped. If pressed during playback, it switches after the stop |
| What it does | Runs `prepare()` again with `Setup.live = true` and reports a latency of 0 to the host |
| Products with `bypass` | Pass the dry signal through, and show "passing through while recording" in the window |
| Saving | Not saved. It is always off when a project is opened |
| Message format | Carries a version number. A plugin with an unknown version is ignored |
| The standard DSP parts | All of them work with a latency of 0 while `live` |

### 8.3 Replay memory

| Item | Rules |
| --- | --- |
| Unit | Grid cells (32 samples) |
| What is remembered | Only the result of the product. The frame (8.1) is computed every time |
| Fingerprint | 128 bits, made from the sound of the input and the side-chain, and the values and movements of the product's parameters. If the product reads `transport()`, the position, the tempo and the time signature are included; if it reads `grid()`, the number of the grid cell is |
| When things count as the same | All fingerprints since `reset()` are the same, or all fingerprints of the last `memory()` seconds plus the latency are the same. If a setting makes `memory()` shorter, the longer one is used for 10 more seconds |
| When they stop matching | If the place where the product was paused is close, it is computed onward from there until it catches up. If it is far, the last `memory()` seconds plus the latency are computed again from the state after `reset()` (before that, only the parameters are run through the 3 times `smooth_ms` in which their movement still counts). Meanwhile the remembered sound plays, and once caught up it moves over in 5 ms. Altogether this takes at most 20 ms, or 200 ms for products whose `memory()` is longer than 1 second |
| The sound after catching up | If it went on from the paused place, it is the same as if it had been computed all along. If it was computed again, the difference is below −120 dBFS, and there is none at all in products that keep nothing beyond `memory()` |
| When it catches up in time | If it catches up within the same grid cell, the computed sound is output as it is, without a crossfade |
| When the remembered sound is about to end | It catches up before the end and moves to computing without a crossfade |
| Where it is kept | Up to 256 MB in memory, and up to 4 GB on the SSD for what does not fit (totals for all plugins). The oldest goes first. What works today is up to 256 MB for each plugin file. The management of the total and the SSD are still to come |
| Products that are not remembered | Those that need less than 0.8 µs per grid cell (there is little to gain), those that cannot catch up within the times above, those with a `memory()` of 30 seconds or more, those that use `write()`, those with a `Job`, `[[saved]]` or `[[file]]` (6.6), and those with `audio.replay = false` |
| When it is not used | When the program that runs the plugin has turned it off (chapter 13), during an export, while the recording switch is on, while the song is stopped, and when the host does not give the position |
| Cleaning up | The file can be read only by its owner. It is deleted when the DAW closes. What a crash leaves behind is deleted at the next start |

### 8.4 Starting in the middle (the history)

A host that wants the sound at one place in a song, without playing everything before it, has to know how far before that place to start. The tail does not say so: a compressor has a silent tail and still follows what was loud a moment ago. `memory()` does not either: it is only until nothing can be heard. So a product can promise a number of samples, and the host can ask for it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/history-en-dark.svg">
  <img src="images/figures/history-en-light.svg" width="760" alt="Two ways to get the sound at one place in a song. One plays from the start of the song. The other starts a little before the place, from the state after reset(). What is before the place is thrown away. From the place on, both are the same to the last bit, if the start was history() samples before it or earlier.">
</picture>

```c
typedef struct volund_history {
    void *self;
    int64_t (*frames)(void *self, int moving); /* -1: nobody knows */
} volund_history;
```

| Format | Where it is |
| --- | --- |
| CLAP | `get_extension()` with the name `volund.history.1` returns it |
| VST3 | `queryInterface()` of the component with the 16 characters `volund.history.1` as the id. The object has one more function after the 3 of `FUnknown`, which returns it |
| AU | Property 64116, global scope |

| Answer | Meaning |
| --- | --- |
| −1 | Unknown. Play from the start of the song |
| 0 | Only the sample itself counts |
| 1 and more | Start this many samples before the place, or a little earlier: at the start of a cell. From the place on, the sound is the same to the last bit as if it had played from the start of the song |

- What is in the number: what the product promises (`history()`, 6.3), the latency, and the common frame. With `moving` not 0, also the time in which a knob that moved is still joined smoothly (7.2), the fade of Bypass and Delta, and the grid: two cells, because a change takes effect at the start of the next one. Pass 0 only if no knob moves in the song before the place.
- Start at the start of a cell of the grid: round the start down to a multiple of 32 samples from the start of the song. A product is told the position in the song once in a cell, and in a cell that starts late it is another one. This holds for the answer 0 too.
- It counts for the audio input and the side-chain alike. Give both from the start on.
- Before the start: a new instance or `reset()`, and every knob at the value that it has in the song at that place, before the sound is started. The position in the song has to be given, as always.
- Ask while the sound is started and no `process()` runs. Before that, and while it runs, the answer is −1. Ask again after another sample rate, another setting, another state or another version: a number is good only for the one that gave it. To be sure about the build, compare its record (chapter 13).
- Turn the replay memory off (8.3) or export. Where that memory computes again, the sound can differ below −120 dBFS.
- "The same" counts 0 and −0 as equal. Which of the two comes out at the end of a rest depends on how the blocks are cut.
- −1 always: products that take notes (a held note is not in the input), products with a `Job` (6.6) unless it is an export (nobody knows when the answer comes), and products with Auto Gain while it is on, or with `moving`. Without `history()` in the product it is −1 too; for a filter, a follower or a random number there is no honest number, and none for a product that moves its own knobs (`write()`, 7.5). A product whose sound is in C, C++ or Zig (6.9) cannot promise one yet.
- `temper` tries out a promise with S23.

## 9. The saved format

All numbers are little-endian.

| Position | Size | Contents |
| --- | --- | --- |
| 0 | 6 | `VOLUND` |
| 6 | 2 | Version of the format (1) |
| 8 | 4 | Length of everything after this |
| 12 | | A row of chunks: 4 characters for the kind, 4 bytes for the length, 4 for the CRC-32, then the contents. The CRC covers the kind, the length and the contents |

| Kind | Contents |
| --- | --- |
| `INFO` | Id and version of the product (UTF-8) |
| `PARM` | The count in 4 bytes, then pairs of a number in 4 bytes and a value in 8 (not the host value but the value in the unit people read). Of all the numbers that load back to the same setting, the roundest one is chosen |
| `VIEW` | The size of the window that the user chose, in 4 bytes (`f32`, 1 is 100 %). Only there once it was resized |
| `NAME` | The name of the sound (chapter 10): where it is from in 1 byte (0 Default, 1 the product, 2 the user), 1 in the next byte if a knob has moved since, then the name (UTF-8). Only there for a sound other than an unchanged Default |
| `SAVE` | The numbers of `[[saved]]` (6.6), one row after the other: the `id` (UTF-8, ending in a 0), the count in 4 bytes, and the numbers (`f32`). Only there if the product has any |
| `FILE` | The files of `[[file]]` (6.6) that were chosen, one after the other: the `id` (UTF-8) and the path (UTF-8, on Linux the bytes as they are), each ending in a 0, the length in 8 bytes, and the SHA-256 in 32 (all 0 if it was never read). Only there if the product has any |

Rules for loading:

- If the length or the CRC does not match, loading fails and nothing changes. Nothing is applied in part.
- If the product id in `INFO` differs, it is refused. Settings of another product are never read just because the numbers match.
- Chunks of an unknown kind and unknown numbers are skipped. Missing parameters and missing numbers of `[[saved]]` get their default. A `[[file]]` that is not mentioned becomes empty.
- A newer version of the format is refused, not guessed at.
- If the beginning differs, the conversion provided by the product (`legacy()`) is tried once. This is for moving existing products over.

## 10. Presets

A preset is one sound with a name. The user makes them in the window, and the product can come with some.

### 10.1 The file

The extension is `.vpreset`, and it is UTF-8 text. **The name of the file is the name of the sound**, so renaming the file renames the sound.

```text
VOLUND-PRESET 1
plugin=com.example.first-blade
drive=9.5
tone=8000
shape=Soft
volund.mix=100
```

- The first two lines come first, in this order. After them, one parameter per line as `id=value`, in any order. A number has a `.` and no unit; for a parameter with steps, it is the name of the step.
- Every parameter goes in except Bypass and Delta. Those two are for listening, not part of the sound, so loading a preset leaves them as they are.
- The rows of `[[saved]]` with `preset = true` (6.6) go in too, as `profile=0.5 0.25 -3e-20`: all numbers of the row, with spaces in between. A row that is too long for one line takes several, each beginning with the `id`, in the order of the numbers. A row is used as a whole. If it does not have exactly `count` numbers or one of them cannot be read, the row gets its default and its lines count as skipped.
- A parameter that is not in the file gets its default, and so does such a row. A number outside the range becomes the nearest end. A line that cannot be used (an unknown id, a value that is not a number or not the name of a step) is skipped, and the window says how many were.
- A number is written with as many digits as it takes to come back as the same value. So a file saved in one format or DAW gives exactly the same sound in another.
- Up to 256 KB, 8,192 lines, and 1,024 bytes per line (the same values as in the code base VOLUND grew out of). It is treated as a file received from someone else and is not trusted: if it is over the limits, or is for another product, it is not loaded.
- It is written to a temporary file first, which then takes the place of the old one. If the power goes out in the middle, the old one is still there.

### 10.2 Where they are

| OS | Folder |
|---|---|
| Windows | `Presets` in `<maker>\<product>` in the Documents folder |
| macOS | `~/Library/Audio/Presets/<maker>/<product>` |
| Linux | `$XDG_DATA_HOME/<maker>/<product>/Presets` (`~/.local/share` without the variable) |

- On macOS it is not in Documents, because reading that folder makes macOS ask the user for permission in the name of the DAW.
- In the names of the maker and the product, a character that cannot be used in a file name becomes `_`.
- The folder is made when the first sound is saved. If there is none, nothing is written on the computer.

### 10.3 In the window

The name of the current sound is in the top row, between the name of the product and Bypass. A dot after it means that a knob has moved since, or that numbers of a row with `preset = true` have changed. The arrows on both sides go to the previous and the next sound. Pressing the name opens the list, from the top:

1. **Save as…** Writes a name, then saves. If you already have a sound with that name, it asks before replacing it.
2. **Back to …** Only after changing to another sound. Goes back to how it was before, including what had not been saved. After going through several sounds, that is the last one you saved or changed.
3. **Default**, where every parameter has its default.
4. The sounds that come with the product.
5. The user's own sounds.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/sounds-en-dark.svg">
  <img src="images/figures/sounds-en-light.svg" width="760" alt="What each action does in each of four situations: nothing open, the list open, writing a name, and asked whether to replace. No cell is empty.">
</picture>

- A name can have up to 40 characters. The characters that cannot be used in a file name on some OS (`< > : " / \ | ? *`), a dot at the start, and the names Windows keeps for itself (such as `CON`) cannot be used on any OS, so that the file can be handed to anyone. For the same reason, the window does not take a character that not every PC can show (11.6).
- If the file cannot be written or read, the window says so in the same place.
- Which sound it is, and whether a knob has moved since, are saved with the project.
- To the DAW, changing the sound looks like moving each knob that differs. So it can be undone in the DAW, and it is recorded if automation is being written. This is not so for the numbers of `[[saved]]`, which a DAW does not know: undoing in the DAW brings back the knobs only. **Back to …** brings back both.
- To take a sound out, remove its file from the folder.
- With the keys, Tab reaches the row after the last button, before it goes back to the first knob. Left and right go to the previous and the next sound, and Enter opens the list. There, the arrows mark a row and Enter chooses it.

### 10.4 Sounds that come with the product

Put `.vpreset` files in `presets/` of the project folder. `volund check` reads them all, and `volund forge` puts them inside the plugin, so no file has to be installed. They are listed in the order of their names. Here a line that cannot be used, a number outside the range, a parameter written twice and a row of `[[saved]]` with another count are errors (C01), since they can still be corrected. There can be up to 512 files, directly in that folder.

The easiest way to make one is to save it in the window, then copy the file from the folder in 10.2.

## 11. The window

When a long list stops moving, only whole columns appear. Pressing the margin cannot select a hidden item. Pointing at the margin or pressing it slides the list on by one column.

### 11.1 Parts

Without a word about the window in `volund.toml`, everything lines up by itself. The names on the left are what `volund look` calls the parts:

| Part | Use |
| --- | --- |
| `v-knob` | Continuous values, and steps that are turned |
| `v-switch`, `v-select` | Steps |
| `v-meter` | `[[readout]]` (5.4) |
| `v-button` | `[[action]]` (5.5) |
| `v-own` | A part from the code of the product (11.2) |

Every part with a value can be dragged, turned with the wheel, set to its default with a double click, typed into, and moved with the arrow keys. Its `help` comes up along the edge of the window when the mouse has rested on it for 0.7 seconds, or when the Tab key came to it, and goes when the part is used. The `help` of a button is shown the same way. It does not come up on a part of the product's own (11.2).

| Action | Knobs | Steps |
| --- | --- | --- |
| Drag | 200 pixels (at 100 %) up or to the right go from end to end | Press a name to choose it |
| Wheel | 1 % per notch | To the next one |
| While holding Shift | An eighth of the movement when dragging, a tenth with the wheel and the arrow keys | The same |
| Double click, Delete | Back to the default | Back to the default |
| Press the name, type a digit | Type a number and a unit. The decimal mark can be a point or a comma. Enter accepts, Escape cancels | None |
| Tab, arrows, Home, End | Next part, move a little, to the end | The same |

`1,000` means one in some countries and a thousand in others, so it is not accepted. Type `1000` or `1`.

Each `[[action]]` sits at the bottom, lined up with the columns of the parameters, in the order written. If they all fit to the right of the choices, they share that row. They show on every page. A button counts when you let go. With `hold = true` it counts after 0.9 seconds of pressing, and shows how far along you are. To call it off, move outside before you let go. Tab and Enter work too (Enter starts a hold, Escape calls it off).

`action.look` chooses the look. Each one moves from where you press, and shows the progress (`cx.show`) and the length of a hold in its own shape:

| `look` | Look and movement |
| --- | --- |
| `lap` (default) | The bold line gathers under your finger, then runs around the rim |
| `ink` | Ink opens from your finger, then falls away |
| `cut` | One blade, two halves. They slip, then meet again |
| `strike` | Struck flat like hot metal. Sparks fly |
| `stack` | Five thin lines gather into one bold line |
| `curl` | The line under the word bends up and closes around it |
| `twang` | Two strings, plucked where you press |
| `keys` | Every letter is a key. The wave runs out from your finger |
| `eclipse` | A shadow crosses the disc. Light leaks where they meet |
| `ripple` | A field of lines makes way for your finger, then the wave spreads |
| `shut` | Two bold bars meet on the word |
| `halftone` | The dots swell, and the swell travels |
| `well` | Frame inside frame. It sinks away from your finger |

The window takes the keyboard only after a press inside it, and only while it needs it. It does not use the space bar, which stays with the DAW for playback.

With two or more `[[page]]`, the window is split into those pages too, and you turn them by pressing the names along the top. Bypass shows on every page. A parameter that is on no page does not appear in the window. Without `page`, everything stays on one sheet as long as it fits in a height of 660 (pixels at 100 %); beyond that, the automatic pages of 8 are used. Moving on with Tab turns the page as well.

If the names of the steps fit side by side, all of them are shown, with a thick line under the chosen one. Off and On alone become a switch, and names that do not fit become a list that opens. The value always changes the moment you press.

`param.look` chooses the look of each parameter. Leave it out for the standard form. For a continuous value:

| `look` | Look and movement |
| --- | --- |
| `uncurl` | Hold it and the ring uncurls into a ruler |
| `swell` | Swells when you press, overshoots a little and settles |
| `centre` | A mark at zero, where it catches slightly |
| `hand` | A clock hand. The marks grow where it points |
| `coil` | A spiral. Three turns around the centre cover the whole range |
| `vernier` | Pull away from the centre for a scale up to 10 times finer |
| `line` | A straight line. It jumps to where you press, and its end sharpens while it moves |
| `string` | A straight string. It catches slightly at zero, and rings when you let go |

For steps that are turned in the place of a knob. Long names can be chosen without opening a list:

| `look` | Look and movement |
| --- | --- |
| `notch` | The ring is cut into steps, and the chosen one grows |
| `dock` | The steps stand in a row and rise around your finger |

For a switch, when the steps are just Off and On:

| `look` | Look and movement |
| --- | --- |
| `slide` | The weight slides across the line |
| `check` | Drawn in one stroke, wiped in one |
| `power` | The ring closes when it is on |
| `lever` | Tips over the top |
| `polarity` | The wave turns itself over |

For the line under names that stand side by side:

| `look` | Movement |
| --- | --- |
| `gather` (default) | Swells the moment you press, holds, then goes |
| `waveform` | The line takes the shape of the chosen sound |
| `chase` | The front leaves first, the back catches up |
| `swim` | Swims across as a wave |
| `drop` | Only the weight flows, through the thin line |
| `pluck` | The thin line shakes like a string |
| `bounce` | Balls up and hops over |
| `roll` | Curls into a wheel and rolls |
| `surge` | The gathered weight turns into the height of a wave |
| `inchworm` | Arches, then reaches forward |
| `grains` | Breaks into grains, flies, and joins again |
| `dent` | The chosen spot sinks, and the line slides into it |

The shape of `waveform` is not a fixed picture. VOLUND makes one more instance of the product, apart from the one you hear, runs a 750 Hz sine at 0 dBFS through it for about 0.1 seconds, and draws one cycle of what comes out. The other parameters keep their current values, and the frame (Mix, Output and so on) is left out. The highest point is always drawn at the same height. While you keep moving a knob, it listens again up to 15 times a second.

Each `[[readout]]` sits below the product's name, lined up with the columns of the parameters, in the order written. It shows on every page. `readout.look` picks how it is shown. Pressing any of them twice in a row puts it back to how it began. For sound (`input`, `output`):

| `look` | How it is shown |
| --- | --- |
| `peak` (default) | Bars for left and right. A mark stays at the highest point, and going over 0 dB colors it until you clear it |
| `swell` | One shape that grows fatter with the level |
| `needle` | A needle |
| `ladder` | A row of steps |
| `loudness` | Perceived loudness (LUFS). You can pick a target |
| `spectrum` | Level by pitch. Rest the mouse on it to read that pitch |
| `spectrogram` | Time across, pitch up. It holds still while pressed |
| `history` | The waveform of the last 6 seconds. It holds still while pressed |
| `scope` | The spread between left and right |
| `correlation` | How alike left and right are, −1 to +1 |
| `stage` | Where between left and right the sound comes from |
| `notes` | Which of the 12 notes are strong |

Graphs. They hold still while pressed, and pressing twice puts them back:

| `look` | How it is shown |
| --- | --- |
| `bars` | Bars. 31 bands, a third of an octave each, with peaks |
| `mirror` | Mirror. The spectrum, opened both ways |
| `wave` | Wave. Locks to the rise, so it stands still |
| `roll` | Stream. The last 4.6 seconds |
| `rain` | Dots. Time across, pitch up, loudness as size |
| `contours` | Contours. A map of the last 2.4 seconds |
| `rivers` | Rivers. High, middle and low, as wide as they are loud |
| `sides` | Mid and side. Up is the middle, down is the width |
| `phase` | Phase. Up is mono safe, down will cancel, band by band |
| `habits` | Habits. Thick where each band spends its time |
| `score` | Score. Which notes rang, over four octaves |
| `chord` | Chord. Twelve notes in fifths. The outline is the chord |
| `strings` | Strings. The string that matches starts to shake |
| `corona` | Corona. The spectrum around a circle |
| `bloom` | Bloom. Bass in the middle, treble at the rim |
| `matrix` | Matrix. Eight by eight, falling |
| `flow` | Flow. A field of needles |
| `air` | Air. Grains pushed by the pressure of the wave |
| `beats` | Beats. Two sources meeting in water |
| `moire` | Moire. Two sets of rings, pulled apart by the bass |
| `swing` | Swing. They fall in step, and out again |
| `drift` | Drift. One line, eight turns |
| `moon` | Moon. The bright side turns |

Solids. Drag to turn them, and press twice to face the way they started:

| `look` | How it is shown |
| --- | --- |
| `waterfall` | Waterfall. The last 2.4 seconds as a range of hills. The front is now |
| `terrain` | Terrain. Land that rises where the sound is loud |
| `sphere` | Sphere. A ball that swells with the bass |
| `torus` | Torus. Each slice is one band, as thick as it is loud |
| `blocks` | Blocks. Pitch runs deep, time runs across |
| `tunnel` | Tunnel. Rings of bass flying toward you |
| `helix` | Helix. One turn is an octave, so the same notes line up |
| `spikes` | Spikes. Low in the middle, high at the tips |
| `ripple` | Rings. Every low hit spreads as a ring |
| `speaker` | Speaker. The cone moves with the bass |
| `ribbon` | Ribbon. A twisted band that widens as it gets louder |
| `vortex` | Vortex. Now is on top, and the past is drawn down |
| `shell` | Shell. Low notes inside, high notes at the mouth |
| `lathe` | Lathe. The spectrum, turned like clay |
| `carousel` | Carousel. The last four seconds, wrapped into a ring |
| `groove` | Groove. The outside is now, the inside is five seconds ago |
| `lattice` | Lattice. Bass in the middle, treble at the corners |
| `strands` | Strands. Each rung is one band |
| `spring` | Springs. Three springs: high, middle and low |
| `gyro` | Gyro. Three hoops: low, middle and high |
| `cube` | Cube. Every face shows the last second |
| `room` | Room. Rays bouncing off the walls |
| `dome` | Dome. Six voices circling overhead |
| `orbit` | Orbit. A path that thickens where it was loud |
| `tie` | Knot. One line that never ends |
| `faders` | Faders. A desk that rides itself |

Water, fire and light. They move when touched and when sound arrives. Press twice to start over:

| `look` | How it is shown |
| --- | --- |
| `marble` | Marbling. Tap to drop ink. Hold for ink and water in turn. Drag to stir |
| `plume` | Ink in water. Twenty thousand grains of ink, sinking and unfolding. Tap to drop more |
| `swarm` | Swarm. Ten thousand grains. They scatter on the bass and gather into a new shape |
| `caustics` | Light in water. Sunlight bent by the waves. Touch the surface |
| `aurora` | Aurora. A curtain as tall as the sound. Pull it aside |
| `beams` | Beams. One lamp, 25 beams, low to high. Drag the lamp |
| `beads` | Droplets. Pull them, join them, or tap to add one |
| `pool` | Pool. Touch the water. Hits fall as rain |
| `fire` | Fire. Low notes burn left, high notes right. Your finger is a match |
| `bolt` | Lightning. It strikes where you touch |
| `smoke` | Smoke. Threads that come apart. Wave them away |
| `sand` | Sand. Sand gathers where the plate stands still |
| `grass` | Grass. Part it with your finger |
| `glass` | Cut glass. Each facet shows the wave behind it from another side. Loud notes crack it, and it heals |
| `anvil` | An anvil. The hammer lands on every note and sparks fly. Tap to strike |
| `breath` | Breath. Air parts around something unseen that swells with the sound |
| `tide` | The tide. Louder is higher water. Drag the moon and the tide follows |
| `wire` | One string, shaking in the shape of the harmonics that sound. Pull it and let go |
| `ember` | Embers. Coals that heat from the core. Drag to blow on them |

Graphs, solids, water, fire and light use no images: every frame is computed. They are all 246 high and fill the width. Once the sound stops and the motion settles, drawing stops too.

For `change`. All of them are measured on the window's side, from the sound before and after:

| `look` | How it is shown |
| --- | --- |
| `overlay` (default) | The spectrum before and after, on top of each other. Thin line before, thick line after. The top right says by how many dB the level changed |
| `difference` | What the product does, band by band in dB, measured from the sound that is playing. The middle line is 0 dB. The scale switches between ±6, 12, 24 and 48 dB so that the curve fits |
| `transfer` | Level in across, level out up. On the diagonal, nothing changed |
| `ghost` | The waveform of the last 3 seconds. The outline is before, the solid part after. It holds still while pressed |
| `residue` | The spectrum of only what changed, and how large it is next to the sound that came in. The thin line is the sound that came in |

With `overlay` and `difference`, rest the mouse on a pitch to read the change there in dB.

For `gain-reduction`:

| `look` | How it is shown |
| --- | --- |
| `reduction` (default) | A bar that comes down from the top, and its trail |

For `value`:

| `look` | How it is shown |
| --- | --- |
| `trace` (default) | A line of the last 6 seconds. It holds still while pressed |
| `level` | Only the value now. If the scale crosses 0, it grows left or right from 0 |

The names in [More window parts](looks.md) work too.

`loudness`, `spectrum`, `spectrogram`, `history`, `overlay`, `difference`, `ghost`, `residue` and `trace` are wide, and spread into what is free in their row.

### 11.2 Putting the window together yourself

With one or more `[[place]]`, only what they name is in the window, right where they say. Nothing in VOLUND itself has to change:

```toml
[ui]
size   = [460, 380]
hidden = ["volund.output"]   # not in the window on purpose

[[place]]
id = "volund.title"
at = [28, 18]

[[place]]
id    = "drive"
at    = [28, 70]
scale = 1.5

[[place]]
own    = "parts::pad"        # a part of your own
params = ["tone", "volund.mix"]
at     = [260, 70]
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/place-en-dark.svg">
  <img src="images/figures/place-en-light.svg" width="760" alt="Each [[place]] in volund.toml puts a knob or a part of your own in the window. The part moves its parameters with values() and hears where they are with set()">
</picture>

- **Start from what you have.** `volund look --places` writes where everything is now to `build/look/places.toml`. With that in `volund.toml`, the window stays the same to the pixel (with `ui.size`, a shade at an edge may differ by 2 of 255). Move things from there. Pages that were made by themselves are written out as `[[page]]`.
- Three rows belong to the frame: `volund.title` (the name of the product), `volund.sounds` (the name of the sound, chapter 10) and `volund.pages` (the names of the pages). A part with `page` is seen on that page only, and then `volund.pages` is needed too.
- Meters and parts of your own are behind, knobs and buttons in front, whatever the order in `volund.toml`. A press goes to what is in front. An opened list covers everything below the top row, or the whole window if a part reaches across the edge of that row or there is no room for 3 names below it.
- `scale` makes a part larger as a whole. Dragging still takes 200 pixels from end to end.
- A parameter that is neither placed nor in `ui.hidden` is reported by `volund check` (U02). `volund temper` also stops when one is partly outside the window.
- The same parameter can be in the window more than once. All of them follow.

**A curve to drag** moves several parameters at once. `look` names it, and the parameters say what they do in it:

```toml
[[place]]
look    = "eq"
at      = [28, 56]
readout = "spectrum"         # the sound behind the line, if you want it
bands   = [
  { shape = "low-cut", hz = "cut" },
  { shape = "bell",    hz = "mid.hz", gain = "mid.gain", q = "mid.q" },
]

[[place]]
look  = "envelope"
at    = [28, 320]
knobs = { attack = "attack", release = "release" }
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/curves-en-dark.svg">
  <img src="images/figures/curves-en-light.svg" width="760" alt="A finger pulls a point of the curve. The part turns its place into two parameters, the frequency and the amount, and both go to the DAW as if two knobs had been turned. The filters in the sound take the two values, and so does a second set of the same filters in the window, which draws the line">
</picture>

| `look` | What it moves | How |
| --- | --- | --- |
| `eq` | Up to 8 `bands`. `shape` is `low-cut`, `high-cut`, `low-shelf`, `high-shelf` or `bell`. `hz` is a parameter in Hz. `gain` is one in dB; a cut has none. `q` is a parameter or a number, 0.7 if it is not written | Drag a point: sideways the frequency, up and down the amount. The wheel, `[` and `]` change the Q. Enter goes to the next band |
| `compressor` | `knobs = { threshold, ratio, knee }`. `knee` can be left out. Threshold and knee are in dB | Drag the bend for the threshold and the right end for the ratio. The wheel, `[` and `]` change the knee |
| `envelope` | `knobs = { attack, decay, sustain, release }`, or only some of them. `sustain` needs `decay`, and between `decay` and `release` it cannot be left out | Drag the corners. Sideways is the time, and the end of the decay also moves the sustain. Enter goes to the next one |

- The DAW records a drag as if each knob had been turned. Only the knobs that really moved are recorded.
- A double click on a point puts back what that point moves. Beside the points, it puts back everything.
- The line of `eq` comes from `volund::dsp::Filter`, and that of `compressor` from `volund::dsp::Compressor`. So it is true for a sound made with these, with the same Q and knee: `low-cut` is `high_pass()`, `high-cut` is `low_pass()`. A filter of another kind sounds different from what is drawn.
- The corners of `envelope` stand where the knobs stand. The picture is not to scale in time.
- `readout` of `eq` is one with `kind = "input"` or `"output"`, and that of `compressor` one with `kind = "input"`: the small dot is the sound now. It does not follow a side-chain. `envelope` has none.
- `eq` is 728 wide and at least 360, `envelope` 476 and at least 240 (`width`). `compressor` is always 224.
- Only what you place has a curve. The window that is made by itself stays as it is.

**A keyboard to play with the mouse**, for a product that receives notes, and **A and B**, for any product:

```toml
[[place]]
look = "keyboard"
at   = [28, 392]

[[place]]
look = "compare"
at   = [532, 14]
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/played-en-dark.svg">
  <img src="images/figures/played-en-light.svg" width="760" alt="A finger on the keyboard in the window. Each time a key goes down or up, the window adds one to the count of that key. At the start of the next block the sound reads the counts: an odd count is a key that is down. The note joins those from the DAW, and the instrument plays both. The keys that are held go back to the window, which lights them">
</picture>

- `keyboard` is 728 wide, which is 4 octaves from C2 (the middle C is C4, number 60). `width` changes how many white keys there are, 26 each: at least 182, one octave. The wheel goes an octave up or down.
- The closer to its front a key is pressed, the harder: from 0.35 at the top to 1. Sliding on goes to the next key.
- Notes from the DAW light the keys too, those of all channels.
- What is played here is heard and not recorded: the DAW is not told. It arrives on channel 1 at the start of a block, so its timing is as coarse as the window and the block. It is for trying a sound.
- It is like a second keyboard on the same channel: if the DAW holds the same key, it is one key, and whoever lets go first ends it.
- It is for the mouse. The keys of the computer do not play it, and Tab passes it by.
- `compare` holds two states of all parameters except Bypass, and of the numbers in `[[saved]]` with `preset = true`. At first B is the same as A. Press A or B to hear it. Left, Right and Enter do the same, and C copies what is heard to the other one. So does Copy.
- Going from A to B, the DAW sees all the parameters that differ move at once. With automation being written, they are written.
- Each has the name of its sound, and its own **Back to …**. The other state lives as long as the plugin. It is not saved in the project: what is heard is.
- A product can have one of each. Neither moves a parameter for U02: each parameter still needs a place of its own.

**A place for a file** is where the user drops or chooses a `[[file]]` (6.6), and where its waveform is:

```toml
[[place]]
look    = "file"
file    = "sample"
readout = "play"     # where the sound is now, if you want it
at      = [28, 62]
```

- It is 728 wide and at least 420 (`width`), and 168 high.
- "Choose" opens the window of the system for choosing a file. On Linux that is the one of the desktop (`xdg-desktop-portal`). Where there is none, the part says so and a file can still be dropped.
- A file can be dropped on it. If the product has only one, anywhere in the window will do. Of several files dropped at once, the first is taken.
- With the keys: Enter chooses, Delete takes the file away, and U uses one whose contents have changed.
- `readout` is one with `kind = "value"`. From 0 to 1 it is how far the sound is, and a line stands there. Below 0 there is none.
- Each file has one place. It moves no parameter.

**A part of your own** is a function in the code of the product. It gets the parameters named in `params` and returns a `Piece`: something that draws itself with lines and text. `use volund::draw::*;` brings in all that is needed. A complete example is in 1.1 of [Window parts](window.md).

| What | How |
| --- | --- |
| Values | From 0 to 1, in the order of `params`, like the way of a knob. `Knob::text(x)` is the value in words, `Knob::place(x)` the place of a value in the unit people read |
| From the DAW | `set(values)` is called before the window opens, and whenever a parameter moves elsewhere. Not in the middle of a press on the part. Before the first picture, the part has up to 1 second of `step()` to get there |
| To the DAW | `values()` is read after every touch and key. What changed goes to the DAW. "Grabbed" and "let go" are sent in pairs by VOLUND, also when the window disappears during a press |
| Steps | The value sent is the nearest step. On letting go, `set` tells the part where the parameter really is |
| Back to the default | A double click or Delete sets all of its parameters to their defaults, and `reset()` is called. To put back only what was pressed, do it in `twice(at)` and return `true` |
| Keys | Tab stops at it if it has `params`. `key()` returns `true` for the keys it uses |
| Sound | With `readout`, `hear()`, or `weigh()` for `kind = "change"` |
| A mistake in it | If it panics, its name is shown in red in its place. The rest of the window, the sound and the DAW go on |

### 11.3 Rules

- It looks at the values about 60 times a second and draws only what changed. While the window is closed, 0 times.
- Drawing takes at most 40 % of the time. A window that needs more than 6.4 ms per frame is drawn less often instead (about 30 times a second at 10 ms). Its motion keeps the same speed, and a touch changes the value just as fast.
- Its memory is returned when the window closes.

### 11.4 The free window (not yet)

Some windows cannot be made of lines and text: a page in HTML, with JavaScript of its own. For those, `ui.engine = "web"` will show `ui/index.html` in the WebView of the OS.

| | Light window (now) | Free window (not yet) |
| --- | --- | --- |
| Made with | `[[place]]` and parts in Rust | HTML, CSS and JavaScript |
| Drawn by | VOLUND (on the CPU) | The OS's WebView |
| Sharing the browser | Not used | One for all plugins of the same maker on Windows, one per DAW on Linux. macOS has not been checked |

```js
const drive = volund.param("drive");
drive.value;                       // the value in the unit people read
drive.text;                        // "6.0 dB"
drive.set(9.5);                    // also recorded in the host's automation
drive.onChange(v => { /* … */ });
volund.readout("gr");              // the value of a [[readout]]
volund.action("learn", "start");   // calls an [[action]]
```

- Only this API will be promised. The text that the page and VOLUND exchange is not.
- Traffic to the outside is stopped by the settings of the page (`default-src 'none'` in the Content-Security-Policy).
- Whatever comes from the page is checked for length, number and range before it is used. Up to 1 MB at a time.
- Japanese text input is still to come in the light window too.

### 11.5 How hosts open the window

| Format | Kind of window | Unit of size | Clock |
| --- | --- | --- | --- |
| CLAP | `x11`, `win32`, `cocoa` | Pixels on Linux and Windows, points on macOS | On Linux the host's `clap.timer-support`, or else calls requested from a thread of its own. On Windows and macOS the window has one |
| VST3 | `X11EmbedWindowID`, `HWND`, `NSView` | The same | On Linux the host's `IRunLoop`. It does not open in hosts without one. On Windows and macOS the window has one |
| AU | `kAudioUnitProperty_CocoaUI` | Points | The window has one |

- It opens inside the host's window. Floating windows are not made.
- It opens at 100 % of the scale the user chose in the OS. The user can resize it within `ui.zoom`, always in the same proportions. The chosen size is saved with the project, and the window opens at that size the next time.
- With `ui.theme = "auto"`, it opens dark if apps are set to dark on Windows or macOS. On Linux there is no one place where every desktop says so, and it opens light.
- If a host sets other proportions, it is drawn in the middle at the size that fits.
- Values moved in the window reach the host as grabbed, moved and released, in that order, and are recorded as automation. If the window is hidden or disappears while something is held, it counts as released.
- A product built with `volund forge --no-window` (chapter 13) has no window, and the host is told so.
- On Linux it talks to the X11 server directly and needs no toolkit. On Wayland desktops it goes through XWayland.

### 11.6 Letters

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/letters-en-dark.svg">
  <img src="images/figures/letters-en-light.svg" width="760" alt="VOLUND has the shapes of Latin and Cyrillic letters and signs. Japanese, Chinese, Korean and Greek are taken from a typeface of the computer. Emoji, Arabic, Thai and others are shown as an empty box, and volund check tells you.">
</picture>

- Names can be written in the languages of Europe with Latin or Cyrillic letters, and in Vietnamese. These letters are inside the plugin.
- Japanese, Chinese, Korean and Greek are read from the files of the typefaces that the OS came with or the user installed. Nothing of the OS is called for this. A letter is looked up once, and then only its shape is kept. The names come out in the ordinary weight.
- On Linux, whether there is such a typeface depends on what was installed. If there is none, the letters are shown as □ on that computer.
- Typefaces with several weights in one file (variable fonts) are used in the weight they start with. Those of the kind `CFF2` are not read.
- Letters with marks may also be written in parts, as macOS does in the names of files. `e` and `´` become é, and so it goes for the voiced letters of Japanese and the syllables of Korean.
- What can be typed into the window is what one key gives, such as é or ж. Input methods, which turn several keys into a letter of Japanese or Chinese, are not supported yet. A sound can be given such a name by renaming its file.
- Languages that join their letters, that run from right to left, or that stack marks (Arabic, Hebrew, Thai, Hindi and others) and emoji are shown as □. `volund check` warns about them (U04), and U04 of `volund temper` fails. The answer does not depend on the typefaces of the computer that checks.

### 11.7 Screen readers

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/aloud-en-dark.svg">
  <img src="images/figures/aloud-en-light.svg" width="760" alt="Every frame the window writes down what is there, and the screen reader reads that. What it asks for is done at the next frame, the same as with the keys. It is told only where the keys went and what changed there">
</picture>

On Windows the window answers UI Automation, on macOS the accessibility interface of AppKit. The product has nothing to do for it, except to write `help`. On Linux there is nothing yet.

| What | Windows | macOS | What it says | What can be asked of it |
| --- | --- | --- | --- | --- |
| A knob, and a choice from steps | Slider | Slider | Its name, its `help`, the value in words such as `6.0 dB`, and where it stands: 0 to 100, or the number of the step | A number, or the value in words. On macOS also one step up or down, and a press |
| Off and On | Check box | Checkbox | Its name, its `help`, and whether it is on | A press |
| An `[[action]]`, and the name of the sound | Button | Button | Its name and its `help`. For the sound, also which one it is and whether it was changed | A press |
| The name of a page | Tab | Radio button | Its name, and whether it is shown | A press |
| `[[readout]]` | Text | Text | Its name, and what it shows now if that can be said in words | |
| A column of the row below the window (25) | Button, or Text for Delay | Button, or Text for Delay | Its title and what stands there, such as `Output: Default` | A press, which opens its list. Nothing of Delay |
| A row of a list that is open | List item | Radio button | Its name, whether it is marked, and on Windows which one of how many it is | To be marked, or a press |
| What is being typed | Edit | Text field | What it is for, what was typed, and in its help what Enter and Escape do | Another text, or on macOS a press for Enter |

- A part of the product itself (11.2) is there once for each parameter it moves.
- While a list is open there are only its rows, and while something is typed there is only the field. Of the pages, only the one that is shown is there.
- What is asked is done at the next frame, about 16 ms later, in the same way as with the keys: the host gets it as grabbed, moved and released. During a press of the mouse nothing is done.
- When the reader brings the keys to a part, they stay in the window. Then Tab, the arrows, Enter and Escape work as written in 11.1, and Space presses. Escape, or a press of the mouse, gives the keys back to the host. Turning the page does not. If the system brings the keys here only to change a value, they go back at the next frame. Without a reader, Space always belongs to the host.
- The reader is told where the keys went, and what changed there. Of something it moved without going there, it is told the result, once. What automation moves elsewhere is not told.
- When a number cannot be read, or a sound of that name is already there, the field changes its name to say so.
- Until a reader asks for the first time, nothing is written down and nothing is loaded for it. From then on the plugin file stays loaded until the host ends, because a reader may hold on to what it was given.

## 12. Support by format

"Direct" is handled by VOLUND's own interfaces, "converted" by clap-wrapper v0.16.0, and "added" is what VOLUND adds to the conversion.

| Feature | CLAP | VST3 | AU | AAX |
| --- | --- | --- | --- | --- |
| Parameters and automation | direct | direct | direct | converted |
| Bypass | direct | direct | direct | added |
| Side-chain | direct | direct | direct | added |
| More outputs and side-chains (5.8) | direct | direct | direct | not yet |
| Latency | direct | direct | direct | converted |
| Tail | direct | direct | direct | no such mechanism |
| Asking for a restart (7.3) | direct | direct | direct | added |
| Recording values the product decides (7.5) | direct | direct | direct | converted |
| Notice of an offline export | direct | direct | direct | added |
| Pages for control surfaces | direct | none | shown as groups of parameters | added |
| Gain reduction | an extension still in draft | none | none | added |

Many DAWs keep the values of parameters in 32 bits. In every format, when one is written back exactly as it was read, the original, finer value stays. So a sound with a name (chapter 10) is the same to the last bit in every DAW.

Rules for AU (version 2, type `aufx`):

| Situation | What happens |
| --- | --- |
| Audio format | 32-bit, with separate memory for each channel. If input and output have different channel counts, it does not start |
| Parameter values | The same as in CLAP (0 to 1 for continuous ones, the number of the step for stepped ones). They are listed in the order of their numbers |
| Parameters moved in the notice just before rendering, and changes and ramps scheduled for a time | Take effect from the grid cell after the given time in that block (7.2) |
| Saving | `data` in the property list macOS prescribes holds the same contents as in CLAP and VST3 (chapter 9). Data of another product or broken data is not read, and the current settings do not change |
| A tail that never ends | It answers 3600 seconds, because infinity breaks hosts that turn it into a whole number |
| Failure in the middle (panic) | It goes silent from that block and returns an error. It sounds again after a stop and a start |
| The DAW's own menu of factory presets (the window has the list, chapter 10), and processing in place | Not yet |

## 13. Commands

Every command has `--help`, `--json`, `--quiet`, `--lang en|ja` and `-C <folder>`. `volund --version` shows the version. Messages are in English unless you add `--lang ja`.

| Command | Main options | What it does |
| --- | --- | --- |
| `new <name>` | `--template`, `--id`, `--maker` | Creates a project from the template. The kinds are in chapter 2. Not in a folder that is not empty. The name consists of lower-case letters, digits and `-`, starts with a letter and has up to 64 characters |
| `check` | `--all <folder>`, `--break` | Only the C checks. Within 10 seconds |
| `forge` | `--install`, `--uninstall`, `--target`, `--format`, `--debug`, `--no-window`, `--clean` | Builds with cargo and puts the result in `build/` (`build/debug/` with `--debug`). `--install` also puts it where the DAW looks. Does not start if `check` fails |
| `live` | `--isolate process\|off`, `--ui`, `--remove` | Swaps the code while you develop |
| `temper` | `--quick`, `--only S01,R03`, `--record` | Runs the checks. `--quick` takes at most 60 seconds. `--record` keeps songs of the current version and their sound (chapter 15) |
| `gather <report>...` | `--expect linux-x86_64` | Puts the reports that `temper` wrote on several systems side by side, one table for each product (chapter 16) |
| `listen` | `--file a.wav`, `--set drive=12`, `--input a.wav`, `--compare <WAV or earlier build>`, `--out <folder>` | Measures a finished sound, or the sound of the product (chapter 16) |
| `repeat <folder>` | `--record`, `--input a.wav`, `--side b.wav`, `--events a.toml`, `--set drive=12`, `--plugin <.clap or .vst3>`, `--out <folder>` | Plays a kept sound again from its saved state and compares it, also on another computer (chapter 16) |
| `assets <file>` | `--in <folder>` | Says which files a saved sound needs, and whether they are here (chapter 16) |
| `look` | `--set drive=12`, `--theme light\|dark`, `--zoom 2`, `--page 2`, `--out <folder>` | Turns the window into an image (chapter 16) |
| `explain <code>` | | Shows the cause, the fix and a corrected example |
| `docs [<word>...]` | | Looks things up in the documents inside the tool (17.1) |
| `library` | `--target` | Makes a library of the DSP parts, for programs in C, C++, Python, Swift and other languages (chapter 24) |
| `mcp` | `--root` | Connects to AI apps (chapter 17) |
| `seal` | `--target macos\|windows\|aax`, `--dry-run` | Signs and verifies |
| `ship` | `--dry-run`, `--publish` | Makes what you distribute |
| `doctor` | | Lists missing tools, each with the command or URL to install it. It never installs anything by itself |

| Exit code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | A check failed. 0 if checks were only skipped |
| 2 | Wrong usage or settings (C01, C02 and C07 as well) |
| 3 | A tool or an SDK is missing |
| 4 | The build failed |
| 5 | A person has to confirm |
| 130 | Interrupted |

- Errors go to standard error. The terminal gets up to 60 lines, and the rest is written to `build/log/`.
- `forge` rebuilds only what changed. Intermediate files are kept in `build/cargo`. `--clean` rebuilds everything.
- One library contains the entry points of all formats, and the same file is placed in the shape of each format.
- AU (`.component`) can only be made for macOS. If you build only for other systems, it is skipped and you are told why.
- The results do not contain the folders of the computer that made them. With the same version of Rust, the files are the same whichever folder you build in (confirmed only for builds made on a Linux PC).
- After the first `forge`, `cargo check` and rust-analyzer work as they are.
- The test host is inside `volund`. Each check runs in a separate process, so that testing goes on even if the plugin crashes or hangs.

### Finding what is missing (`doctor`)

`volund doctor` works in any folder, also before there is a project. It does not judge from names: it asks each tool for its version, and builds an empty library the way `forge` does. It takes a few seconds, removes what it made, installs nothing and does not use the network.

| What | Needed | Without it |
| --- | --- | --- |
| Rust 1.91 or later | Yes | Nothing can be built. Exit code 3 |
| The standard library for this computer. On macOS, those for Apple silicon and Intel | Yes | The same |
| A linker: `rust-lld`, which comes with Rust. In a project with `build.linker = "system"`, the one of this computer | Yes | The same |
| The standard libraries for the other systems | | `forge --target` cannot build for them |
| git | | C03 cannot compare with the last commit |
| `clap-validator`, `vst3-validator` | | F01 and F02 are skipped |

- Everything that is missing comes with the command that installs it, or the address to get it from. The command is on a line of its own.
- With `--json`, `tools` has one item for each: `name`, `state` (`ready` or `missing`), `needed`, `use` (what it is for, if it is not needed), and `found` or `fix`.

### Putting it where the DAW looks (`forge --install`)

`volund forge --install` builds for this computer and copies every format to the folder of the current user. No administrator rights are needed. Then have the DAW scan its plug-ins again.

| Format | Windows | macOS | Linux |
| --- | --- | --- | --- |
| CLAP | `%LOCALAPPDATA%\Programs\Common\CLAP` | `~/Library/Audio/Plug-Ins/CLAP` | `~/.clap` |
| VST3 | `%LOCALAPPDATA%\Programs\Common\VST3` | `~/Library/Audio/Plug-Ins/VST3` | `~/.vst3` |
| AU | | `~/Library/Audio/Plug-Ins/Components` | |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/install-en-dark.svg">
  <img src="images/figures/install-en-light.svg" width="760" alt="If nothing is there under that name, --install copies the plugin. If an earlier --install put it there, or it has the same plugin.id, it is replaced. If it is someone else's, nothing is copied and you are told.">
</picture>

- It never overwrites a plug-in that is not yours. If one with the same name is there, and it is neither what an earlier `--install` put there nor a build with this `plugin.id`, nothing is copied and you are told.
- What was put there is remembered in `build/installed.txt`. If you change `plugin.name`, the copy under the earlier name is taken out, so that the DAW does not show two.
- A DAW that has the plug-in open keeps the old one until it loads it again. Windows does not let go of a file in use: you are told to close the DAW.
- `volund forge --uninstall` takes out what `--install` put there. It builds nothing.
- `--target` cannot be combined with it: a file for another system is of no use here.

### Building for other systems (`forge --target`)

One computer can build for every OS. You need neither a Mac nor Visual Studio.

| Name | What you get | Where it runs |
| --- | --- | --- |
| `windows` | x64 | Windows 10 and later |
| `windows-arm` | ARM64 | Windows 11 and later |
| `macos` | One file for both Apple silicon and Intel | macOS 11 and later |
| `linux` | x64 | glibc 2.17 (2012) and later |
| `linux-arm` | ARM64 | glibc 2.17 and later |

- You can list as many as you like, as in `--target windows macos`. `all` means all 5. They are built at the same time.
- Each target goes to its own folder, such as `build/windows/`. Without `--target`, the build for this computer goes to `build/`. For the same target, both ways give the same file.
- If the standard library for a target is missing, it stops with exit code 3 and shows the command that installs it (`rustup target add …`). It never installs anything by itself.
- For linking it uses only the tool that comes with Rust (`rust-lld`) and VOLUND's own list of the names of OS functions and the libraries they are in. It neither uses nor contains anything from the OS vendors' development kits.
- If the standard library of a newer Rust uses a name that is not in the list, its place is inferred, the name is added, and you get a warning. Unknown names used by the product and names of math functions (6.7) are not added but are errors.
- Products that bring in libraries of C or C++ set `build.linker = "system"`. The DSP itself can be in C, C++ or Zig without it (6.9). You then have to provide the tools that link for the target OS.
- For macOS, the file only gets the ad-hoc signature it needs to run. The signature and notarization for distribution are the job of `seal` (chapter 19).
- Testing happens on the target OS. Take the whole `build/` folder there, and `temper` finds the part for that OS.

### Several products in one file (a suite)

Ten effects need not be ten files. A folder whose `volund.toml` has `[suite]` in place of `[plugin]` joins products into one file per format, and every host lists each of them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/suite-en-dark.svg">
  <img src="images/figures/suite-en-light.svg" width="760" alt="The products stay in their own folders and go into one file. VOLUND is in there once, and the DAW lists every product. Each sounds the way it does on its own">
</picture>

```toml
[suite]
id = "com.example.everything"
name = "Example Everything"
version = "1.0.0"
products = ["first-blade", "../second-blade"]

[formats]
build = ["clap", "vst3", "au"]
```

| Item | Meaning |
| --- | --- |
| `suite.id` | Written like `plugin.id`, and different from that of every product. macOS uses it to tell files apart |
| `suite.name`, `suite.version` | The name of the file, and its version. Each product keeps its own name and version |
| `suite.products` | The product folders, seen from this `volund.toml`, with `/` between names. Hosts get them in this order |
| `formats.build` | As in chapter 3. This one counts, not those of the products |

- `check`, `forge` and `temper` work in this folder with all their options. `look`, `listen`, `check --break` and `temper --record` are for one product: use `-C first-blade`.
- A product stays a project of its own. Its folder is only read, except that `check` writes new numbers to its `volund.lock`. Which versions of other crates were used is kept in `Cargo.lock` next to the `volund.toml` of the suite.
- The ids and numbers are the same as in the file of the product alone, so a project saved with one opens with the other. Install only one of the two: a DAW that finds both has the same product twice.
- VOLUND is in the file once. The templates `drive`, `synth` and `delay` are 3,894 KB as three files and 1,335 KB as one (CLAP, Linux, x64).
- `check` also looks for products that a host could not tell apart (C04).
- `temper` runs all checks on each product in the file, and the results name the product. The songs recorded with a product (chapter 15) are played back with the suite too. `vst3-validator` always looks at the whole file, so it runs once.
- In a suite, `env!("CARGO_MANIFEST_DIR")` in the code of a product is another folder. `include_bytes!("../sounds/a.wav")`, which starts from the source file, works in both. `[profile]` in the `Cargo.toml` of a product is not used. If one product has `build.linker = "system"`, the whole file is linked that way.

Products whose DSP is in C, C++ or Zig (6.9) go in as well. All of them have a function `volund_core_entry`, and perhaps more with the same name, so `forge` first compiles each one by itself and puts a name of its own before each of their names. Nothing in their sources changes.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/named-en-dark.svg">
  <img src="images/figures/named-en-light.svg" width="760" alt="Two products in C each have a function with the name mix. build.rs compiles each of them by itself. forge puts volund_p0_ before the names of the first and volund_p1_ before those of the second, and both go into one file without getting in each other's way">
</picture>

- Their `build.rs` runs in a copy of the product folder, without the `build/`, `dist/`, `target/` and hidden folders at its top. A file outside of the product folder has to be named by its full place.
- `build.rs` has to pass on the DSP as object files, with `cargo::rustc-link-arg=`, as the one from `volund new` does. Names inside a library (`.a`, `.lib`) stay as they are. So two products must not bring in different versions of the same library.
- Names in the object files do change. A library, or code in `src/lib.rs` other than the core itself, cannot call a function in them by its name; the linker then says that the name is missing.
- Write the folder of a library from `CARGO_MANIFEST_DIR`, as in `cargo::rustc-link-search=native={CARGO_MANIFEST_DIR}/lib`. cargo looks for a shorter one from the folder of the suite.
- For macOS, every product is made for Intel and for ARM, also when it is alone. A library of your own has to hold both: `cc -arch x86_64 -arch arm64 -c`, and then `libtool -static`, not `ar`. Otherwise the linker says that its names are missing.
- What `build.rs` says for the code in Rust (`rustc-env`, `rustc-cfg`) reaches the product as on its own.

### For a game or another program (`forge --no-window`)

A program that plays sound through a plugin and never shows it can do without two things.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/windowless-en-dark.svg">
  <img src="images/figures/windowless-en-light.svg" width="760" alt="A build without the window leaves out the window and nothing else. The program that runs the plugin can turn off the replay memory. Either way the sound is the same, down to the bit">
</picture>

**The window.** `volund forge --no-window` leaves out everything that draws. A product with 6 knobs shrinks from 1,330 KB to 812 KB (Linux, x64). The host is told that there is no window. Everything else stays: the same knobs, saved projects, presets and sound. `temper` skips the checks of the window (U02, U04), and `look` says that there is none. The result takes the place of the usual build in `build/`, so build again without `--no-window` before you hand the plugin to people who use a DAW.

**The replay memory** (8.3). The program that runs the plugin can turn it off and still pass the position in the song, which effects that follow the tempo need. It gets the address of this from the plugin:

```c
typedef struct volund_replay {
    void *self;
    void (*set)(void *self, int on); /* 0 turns it off */
} volund_replay;
```

| Format | Where it is |
| --- | --- |
| CLAP | `get_extension()` with the name `volund.replay.01` returns it |
| VST3 | `queryInterface()` of the component with the 16 characters `volund.replay.01` as the id. The object has one more function after the 3 of `FUnknown`, which returns it |
| AU | Property 64117, global scope |

`set()` can be called on any thread and holds from the next time the sound is started. Without the memory, everything is computed every time, as in the first playback.

### In a host of your own

What a product offers to a host is CLAP, VST3 and AU, and a host needs nothing else. [examples/host](../examples/host) is a small host in Rust for CLAP, without a window, a sound device or any other library. It lists the calls in their order, with the thread of each, and plays a folder of `volund repeat` (16.3) to see whether the sound is the same to the last bit. The host inside the tool is for the checks, and there is no promise that it stays as it is.

### Which sound is in a build (the record)

Two builds can have the same `plugin.id` and the same version and still sound different. So `forge` puts a record next to every result: `build/First Blade.clap.json` for `build/First Blade.clap`. A host can compare the record of its own plugin with the one that a song was made with, before it plays anything.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/engine-en-dark.svg">
  <img src="images/figures/engine-en-light.svg" width="760" alt="What goes into the number of the sound, and what does not. The source of the product and the files it reads, the settings that reach the sound, the other libraries, and the sound part of VOLUND run together into one number, engine. Names, help texts, the version, the look of the window, and the system and CPU stay outside. A build for Windows and one for macOS are two different files with the same engine.">
</picture>

```json
{
  "format": 1,
  "volund": "0.1.0",
  "rust": "rustc 1.91.0 (f8297e351 2025-10-28)",
  "options": { "debug": false, "window": true },
  "file": { "path": "First Blade.clap", "format": "clap", "os": "linux", "cpu": ["x86_64"], "sha256": "5b1c…" },
  "products": [{ "id": "com.example.first-blade", "name": "First Blade", "version": "0.1.0", "engine": "c07e…", "state_format": 1 }]
}
```

| Item | Meaning |
| --- | --- |
| `format` | The version of the record |
| `volund`, `rust`, `options` | What built it, and how: `debug` with `--debug`, `window` unless `--no-window` |
| `file` | This one file: its format, system and CPUs, and the SHA-256 of the program in it. `path` is the place of that program, seen from the record |
| `products` | The products in it, one unless it is a suite. `state_format` is the version of the saved format (chapter 9) |
| `engine` | The number of everything that decides the sound. It is the same for every format, system and CPU |

What goes into `engine`: the source files that the compiler read, also those of a `build.rs` and the files brought in with `include_bytes!`; `Cargo.toml`; the name, version and checksum of every library that cargo fetched; the settings in `volund.toml` that reach the sound (`[audio]`, `[frame]`, the numbers, ranges, curves and defaults of the parameters, the names of steps in their order, the ids of buttons and of `[[saved]]`); and the parts of VOLUND that take part in the sound. Names, help texts, units, the version, presets and everything about the window in `volund.toml` do not.

What can be said from two records:

| The records | What it means |
| --- | --- |
| The same `id` and the same `engine` | Made from the same source of the sound. It does not prove that the sound is the same: nothing was played |
| The same `id`, another `engine` | Something that could change the sound is different. It may still sound the same: a comment in the source, or the code of a part that you draw yourself, counts too |
| No record, or `sha256` does not fit the file | Nobody can say. So it is with builds from before there were records, and with a file that was changed afterwards |

- To find out whether the sound is the same, play it (`volund temper`, S14) or compare two files (`volund listen --compare`, `first_bit`).
- Not in the number: the C compiler that a `build.rs` calls, `RUSTFLAGS`, and files that a `build.rs` reads without telling cargo (`rerun-if-changed`).
- `--install` does not copy the record. When you hand out a plugin, put the record next to it. Signing changes the file, so its `sha256` has to be taken again after that.
- With `--json`, `files` has the records as `record/clap` and so on.

## 14. Output for machines

The shape of `--json` is the same for all commands. Standard output contains this JSON and nothing else.

```json
{
  "volund": "0.1.0",
  "command": "temper",
  "ok": false,
  "summary": "52 checks: 49 passed, 1 failed, 2 skipped",
  "relaxed": [],
  "problems": [
    {
      "code": "R01",
      "severity": "error",
      "title": "Memory was allocated on the audio thread",
      "where": { "file": "src/lib.rs", "line": 19 },
      "found": "3 times",
      "expected": "0 times",
      "why": "process() resizes a Vec",
      "fix": "allocate the size you need in prepare()",
      "explain": "volund explain R01"
    }
  ],
  "skipped": [
    { "code": "F03", "reason": "auval exists only on macOS" },
    { "code": "F04", "reason": "VOLUND_AAX_SDK is not set" }
  ],
  "files": { "report": "build/temper/report.json" }
}
```

- `relaxed` lists the checks whose limit has been relaxed, with the reasons. When it is not empty, `summary` always says so too.
- `where`, `why` and `fix` are there only when they are known. They are never filled in by guessing.
- `code` is the code of a check. Problems without one use `usage`, `tool` (a tool is missing), `compile`, `link`, `cargo`, `file` (reading or writing), `person` (a person has to confirm) or `internal` (a bug in VOLUND).
- `temper` writes the results of every check to `build/temper/report.json`. It removes the file of the last time first, so a run that ends early leaves none. The version for people will be made once the look is decided.
- Items may be added, but they are never removed and never change their meaning.

## 15. Checks

### C Settings and numbers (7)

| Code | What is checked | Passes when |
| --- | --- | --- |
| C01 | Form, types and ranges in `volund.toml`, and the sounds in `presets/` (10.4) | It follows the same rules as the JSON Schema |
| C02 | Form of ids and 4-character codes | As in 3.2 |
| C03 | Compatibility of the numbers | 0 numbers disappeared or changed |
| C04 | Clashes between products (`--all`) | 0 |
| C05 | Missing AAX items | Categories, channel layouts and pages are complete, and short names do not clash |
| C06 | Things that must not be included | 0 traces of the AAX SDK, keys, and builds made with `live` |
| C07 | Help texts | Every parameter and button has `help` |

### S Sound (22)

| Code | What is checked | Passes when |
| --- | --- | --- |
| S01 | The same sound at other block sizes (1, 7, 32, 64, 480, 1024, 4096) | The difference is below −120 dBFS |
| S02 | 6 sample rates from 44.1 to 192 kHz | S and P pass at all of them. The levels at 192 kHz and 96 kHz differ by at most 3 dB |
| S03 | The reported latency and the measured one | They differ by 0 samples. An instrument starts within 1 ms of the key. No sound at all is a failure |
| S04 | The reported tail | It is at least as long as the measured one |
| S05 | After `reset()` | No sound remains. The next sound is bit-identical to that of a new instance |
| S06 | NaN, ∞ and extremely large input | Back to finite values by the next block |
| S07 | The cost of silence and tiny values | At most 2 times the usual |
| S08 | Blocks of 0 and 1 frames, and longer than announced | No crash, and the same sound |
| S09 | Restarting with another rate and block size | The same sound as a new instance |
| S10 | The same export twice | Bit-identical |
| S11 | Odd values for the tempo, the time signature and the bar position | No crash, and at most 5 times the time |
| S12 | Mono, stereo, no side-chain | No crash, and finite values. In mono the second channel is not read. With the side-chain switched off and with silence on it, the difference stays below −120 dBFS |
| S13 | Mix at 0 %, and Bypass | Below −120 dBFS from the dry signal with the latency compensated. Bypass silences an instrument |
| S14 | The sound of songs from previous versions | The difference from the recorded sound is below −120 dBFS. The committed records are intact |
| S15 | The recording switch | Both the reported and the measured latency are 0 samples. Products with `bypass` give the dry signal |
| S16 | Changing parameters and input during replay | After the time given in 8.3, below −120 dBFS from the sound made by computing alone |
| S17 | Playing from the middle | After `memory()` seconds (for an instrument, counted from when the keys held before are up), below −120 dBFS from the sound played from the start |
| S18 | Sound returned from the replay memory | Bit-identical if it is the same from the start, below −120 dBFS where it was computed again |
| S19 | Pressing the buttons in the window | No crash, finite values. The sound after a press differs by less than −120 dBFS between block lengths. The product asks about every button with `cx.pressed()` |
| S20 | What a finger does to a single note | No crash, finite values. In a product with `audio.mpe`, bending one note changes the sound |
| S21 | The notes that are sent | The same ones at the same samples at other block sizes and the second time. Every key is pressed and released in turns, and nothing rings after the host has stopped |
| S23 | Starting `history()` samples before a place | Every sample from that place on is the same as when played from the start, with knobs that stand still and with knobs that move. Skipped if the product promises nothing |
| S24 | Switching the outputs and side-chains of `[[output]]` and `[[sidechain]]` on and off (5.8) | No crash, finite values, in stereo and in mono. With one output off, every other one but the main one stays the same to the last bit. No key is heard only on an output that is off. With a side-chain switched off and with silence on it, the difference stays below −120 dBFS. Skipped if the product has neither |

### P Parameters and saving (6)

| Code | What is checked | Passes when |
| --- | --- | --- |
| P01 | All extreme values, and random settings | Finite values that never exceed +24 dBFS |
| P02 | Saving and loading. In products with `[[saved]]`, also after pressing each button | The same values and the same sound |
| P03 | Saved data that is cut short, has 1 broken byte, or is nonsense | No crash. The settings do not change |
| P04 | Songs saved by previous versions | All of them open |
| P05 | Recording of parameter movements | Every start has an end |
| P06 | Value → text → value → text | Both texts are the same |

### R Real-time safety (5)

| Code | What is checked | Passes when |
| --- | --- | --- |
| R01 | Allocating and freeing memory on the audio thread | 0 times |
| R02 | Locks and waiting on the audio thread (RealtimeSanitizer) | 0 times |
| R03 | The audio, window and main threads running at the same time (ThreadSanitizer) | 0 races |
| R04 | Memory errors and undefined behavior (Address, UndefinedBehavior) | 0 |
| R05 | Opening and closing 100 times | Memory use does not keep growing |

### U Window (6)

| Code | What is checked | Passes when |
| --- | --- | --- |
| U01 | Opening | 0 errors, 0 connections to the outside |
| U02 | The link between parts and parameters | 0 parameters that are neither in the window nor in `ui.hidden`, 0 that are partly outside it |
| U03 | Using only the keyboard | Every value can be moved and has a name |
| U04 | The text in the window (75 to 200 %) | 0 texts cut off, 0 letters that not every computer can show (11.6), 0 that overflow or overlap. `volund check` already warns about the letters |
| U05 | First start, no presets, error screens | Each of them shows something |
| U06 | The free window (11.4) in the WebView of each OS | Parts are at most 1 pixel apart |

### F Formats (5)

| Code | What is checked | Passes when |
| --- | --- | --- |
| F01 | clap-validator | 0 failures |
| F02 | Steinberg's VST3 validator | 0 failures |
| F03 | auval (macOS) | Success |
| F04 | The AAX description (when the SDK is there) | Numbers, categories and layouts are the same as in `volund.lock` |
| F05 | The Pro Tools checklist | A person fills it in, and every item has a result |

`--quick` runs all of C, and S01, S03, S06, S14, S15, S16, S19, S20, S21, S23, S24, P02, P03, P04, R01, U01, U02 and F01.

### How things are measured

Only what matters for reading the results is written here.

- The test host always plays with a real song position and sends parameters the way real DAWs do. The settings are the defaults, and random settings in which every parameter moves.
- A difference is the largest difference between two outputs, with 0 dBFS = 1.0.
- S02: what already failed at 48 kHz is only reported by its code. Sounds are compared by their level in each third of an octave, and by their level in sections from 0 to 640 ms after they start and after they stop. This finds coefficients and lengths that assume a fixed sample rate.
- S03: read from the difference between the output with a 1-sample sound and without it. Products that spread it out so far that it cannot be read, such as reverbs, are skipped.
- S04: until it has fallen by 80 dB from its level just before the stop. Up to 120 seconds.
- S06, P01: broken values that the frame hid by making them silent also count as failures (only CLAP has a way of telling the host). P01 compares after rounding to 1/1000 dB.
- S07, S11: the CPU time is measured many times and the smallest values are compared. If the limit is exceeded, the computer may just be busy, so it is measured again until the answer has moved by less than 1 % for 3 seconds, for up to 20 seconds.
- S14: the difference is not the largest one but the average level in each of 32 sections of the song. The sound itself is not kept, so this is an estimate (single sections can be off by about 10 dB). Even when it stays within the limit, the result gives the size if as much as 1 bit differs.
- S16 and S18: if the product receives or sends notes, skip these checks before playing the test signal. Otherwise the same sound and parameters go through one instance that always uses the replay memory and one that only computes, and the two are compared. Replay starts only once it is known to continue for more than twice `memory()`, so the song is longer than that. In products whose `memory()` grows in the middle of a song when a parameter moves, nothing can be remembered while it grows, so the second pass computes that place again too (8.3). If no sound is replayed, skip the check.
- S17: compare playback from the start with playback from the middle. Both runs compute the sound, even for products that receive or send notes.
- S16 to S18: products not made with VOLUND, products that move parameters with `write()`, and products whose `memory()` is longer than 30 seconds are skipped.
- S19: presses each one alone, all at once, the same one 3 times in a row, and all of them during rest. Block lengths are 7, 480 and 4096. Products without buttons, and products not made with VOLUND, are skipped. R01 presses each one too, with sound playing.
- S20: one key is held, and its pitch, its pressure and its slide are moved, one at a time. The pitch has to be heard; the result says which of the other two are. Products without `audio.mpe` are skipped. In products with it, the fingers also move in the song that all other checks play, except S14.
- S21: 1.5 seconds with keys held and 0.5 seconds without, at tempo 120 and with 4 settings, in blocks of 480, 1, 64 and 4096 samples and of changing lengths, 0 among them. Then the host stops. A product that never sends a note fails. In a `note-effect` the checks that compare sound are skipped, because on silence they would pass without having looked at anything.
- S23: the default and 4 random settings. Loud, quiet and silent parts come in turns, so that something loud lies just before most places. It starts at 3 cells of the grid, in blocks of 480, 1, and 4096, 33 and 7 samples. Products with a `history()` longer than 30 seconds, and products that move a knob by themselves, are skipped.
- S24: the default and 2 random settings. The keys from 24 to 96 are pressed one after another, because a drum has a key of its own. To find sounds that are lost, each key is then played alone from silence, with all outputs on and with all of them off. Every other check listens to all outputs together, and has noise on all side-chains.
- P03: if the saved values come back unchanged even though the data is broken, it passes.
- R05: it fails if memory keeps growing every time after the 50th.
- U04: reads back every text the window drew, with its place. Values are the defaults, both ends, two points in between and every step; all pages and the opened lists are included. Overlap is judged only between different parts.
- F01: for products whose only parameter is Bypass, `param-set-events` and `param-set-no-cookies` are not counted. These two always send the value that is already set and then complain that nothing changed, so no such product can pass them.
- F03: macOS opens an AU only from the folders it looks in. So `temper` puts the build into `~/Library/Audio/Plug-Ins/Components`, runs `auval`, and takes it out again. If the same build is there already, it stays. If another build is there, or in the folder for all users, nothing is touched and the check is skipped: `volund forge --install` brings it up to date. macOS remembers the build that was there before, and `auval` would pass that one. So `AudioComponentRegistrar`, the program that keeps the list, is stopped first. It starts by itself and reads the folders again. Only one AU is looked at at a time.
- If a single call takes more than 10 seconds, or one check more than 600, it is taken as never ending and stopped.
- Only checks whose limit is a single number can be relaxed with `temper.allow`.

### Records of songs from previous versions (S14, P04)

They find changes in the sound that you did not mean to make, and songs that no longer open, before you release.

- When you release, run `volund temper --record` and commit the resulting `tests/states/0.1.0.toml`. It is about 5 KB per version.
- It contains 4 songs: one with the default settings, two with random settings, and one in which the parameters move while it plays. Each has its saved data (chapter 9), the movements of its parameters, and a fingerprint of the sound it made.
- What is played is 1 second of noise and 1 second of silence, at 44.1, 48 or 96 kHz. If the latency has changed, the reported amount is compensated before comparing (if parameters now take effect at another place relative to the sound, that is a different sound).
- The fingerprint is a hash of all samples, plus 4 numbers for each of 32 sections. The sound itself is not kept, but you can tell whether even 1 bit differs, and roughly how large the difference is and where. The fingerprint is the same whichever OS and CPU records it (6.7).
- From then on, `temper` opens the songs of every version on record with the current plugin (P04), plays them and compares (S14). In a product that has gained parameters, the new ones have their defaults.
- **Committed records are protected.** Before the commit you can record again as often as you like. In a folder without git, all records at hand are protected. If a protected record has been edited by hand or deleted, S14 stops you.
- To change the sound, raise `version` first and then record. The sound of a protected version cannot change while the version stays the same.
- If the sound of songs from previous versions changes as well, it lists the songs that change and stops with exit code 5. Only when you type the name of the product at an interactive terminal are the fingerprints replaced with those of the new sound. The songs themselves stay.
- For small differences within the limit, the earlier fingerprints are not replaced, so that the sound is always compared with the first one even if it drifts little by little.
- Products that fail S10, P01 or P04 are not recorded.

## 16. listen and look

### 16.1 listen

There are two ways to use it. `--file` measures a sound that is already finished, whatever made it. Without `--file`, a sound goes through the product (at the end of this section). Neither of them judges whether something is good or bad. They only say what they measured, so the exit code is 0 whatever they find.

`volund listen --file a.wav` works in any folder, also without a project. `--compare b.wav` adds what is different in the second file. It reads WAV with 1 or 2 channels from 8 to 768 kHz: 16, 24 or 32 bits, and 32 or 64 bits floating point.

| What | In `--json` | How it is measured |
| --- | --- | --- |
| The file | `file` | Sample rate, channels, `format`, and the length in samples and seconds. `header_samples` is the length that the header promises (`null` if it does not say), and `rest_bytes` how many bytes at the end are not a whole sample |
| Level | `level` | `lufs` over the whole file, `loudest_lufs` of the loudest 3 seconds, `true_peak_dbtp` between the samples, `peak_dbfs`, `rms_dbfs` |
| Level over time | `parts` | The file in 32 equal parts, each with where it starts, `rms_dbfs` and `peak_dbfs` |
| Pitch | `octaves_db` | The strength of 10 octaves, from 31.5 Hz to 16 kHz |
| Left and right | `sides` | `left_dbfs`, `right_dbfs`, and `alike`: 1 the same, 0 unrelated, −1 opposite |
| Fingerprint | `print` | The same only if every sample is the same |
| Sudden steps | `steps` | The two sides of one sample do not join: a click |
| Edges that come back | `edges` | Steps that repeat within 50 ms: a saw or a square, or a fault in every block. With the usual distance between them |
| Gaps | `gaps` | From 1 ms to 1 second of silence in the middle of a sound |
| Silence | `silences` | Both channels silent for 1 second or longer, also at the start and the end |
| Clipping | `clips` | 3 or more samples in a row at exactly the highest or lowest value of the file, where the wave runs into it. `over` counts the samples beyond 0 dBFS |
| DC | `dc` | How far the middle is from 0, if it is on the same side in every second. Otherwise 0 |
| Values that are not numbers | `not_numbers` | Counted, and measured as 0 |

- `steps`, `gaps`, `silences`, `clips` and `not_numbers` have `count` and `list`. The list has the first 100, each with `at_sample` (the first sample is 0), `at_s` and `channel` (`left`, `right` or `both`). For a file with 1 channel it is `left`.
- A step counts if it is at least −50 dBFS and a tenth of the level around it, larger than the change in slope, and 4 times larger than any other within 1.5 ms. If the sound is 1.5 times louder both 5 ms and 20 ms long after it, it is taken as the start of a sound, such as a drum, and not reported.
- So a click is not found while noise or cymbals sound that are about as sharp, and neither is one at the very moment a loud sound starts. In our samples, 97 % of the steps were found in a bass, all of them in a chord, and about half of them in music with drums. What was reported was always in the right place. A block that is played twice is not found either, unless its ends do not join.
- 3 minutes in stereo take 5 seconds at most.
- A file that ends before its header says, as when a recording was cut off, is measured as far as it goes. That something is missing is told in the summary. A header with 0, or with a length of 2 or 4 GiB or up to 64 KiB less that the file does not reach, is taken as one that does not say: programs that write into a pipe leave it so.
- JSON has no numbers for ∞ and for what is not a number. No command writes them with `--json`: they are `null`.

With `--compare`, `difference` says how the second file differs. Both need the same sample rate and number of channels.

| In `difference` | Meaning |
| --- | --- |
| `same` | Every sample is the same, and so is the length |
| `samples`, `header_samples`, `rest_bytes` | The length of the second file, as in `file` |
| `first_bit` | The first sample that is not the same to the last bit (`at_sample`, `at_s`, `channel`), before anything is moved and however small the difference is. `null` if `same`. If one file ends there and all before is the same, `ended` is `first` or `second`, and otherwise `null` |
| `shift_samples` | How much later the same sound comes in the second file, up to 16,384 samples. What follows is measured after moving it back |
| `both_samples` | How many samples are there in both after that. What follows is measured of these |
| `missing_samples`, `extra_samples` | What only the first file has, and what only the second has: `before` those samples, and `after` them |
| `alike` | How alike the two are in those: 1 the same shape. Below 0.5 they are taken as different sounds |
| `largest_dbfs`, `at_sample`, `at_s`, `channel` | The largest difference and its place in the first file |
| `first_sample` | The first place where they differ by more than −120 dBFS |
| `rms_dbfs`, `louder_db` | The level of the difference, and how much louder the second file is |
| `not_numbers` | The values of the second file that are not numbers, with their places in it. Those of the first are in `not_numbers` above |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/laid-en-dark.svg">
  <img src="images/figures/laid-en-light.svg" width="760" alt="Two files laid over each other in five ways. When the second comes later, what it has before the first begins is the shift. When it ends earlier, the rest of the first is missing. A value that is not a number counts as 0, in both files, and is told. An empty file has nothing to compare. The first different bit is looked for before all this, in the files as they are.">
</picture>

What is said for every way in which two files can differ:

| The second file | `same` | `shift_samples` | `alike` | In words |
| --- | --- | --- | --- | --- |
| Has the same samples | `true` | 0 | 1 | The same in every sample |
| The same sound, later or earlier | `false` | There | 1 | By how much, and otherwise the same |
| The same sound, but it ends earlier or later | `false` | There | 1 | How many samples are in both, and how many are missing or more |
| Another level, or places that differ | `false` | There | 0.5 or more | The largest difference and its place |
| Values that are not numbers, in either file | `false` | As with 0 there | As with 0 there | The same as with 0 there, and how many there are in each |
| Another sound | `false` | Not there | Below 0.5 | A different sound, and its length if that differs |
| Either file has no samples | `false` | Not there | `null` | Nothing to compare |
| Neither file has samples | `true` | Not there | `null` | Nothing to compare |

`same` and `first_bit` look at the samples as they were read, as 32-bit floating point, and everything else at the sound. So 0 in place of a value that is not a number is not the same, even though the two then sound alike. `missing_samples` and `extra_samples` are only there together with `shift_samples`: without it, nobody knows how the two lie over each other.

The image goes to `build/listen/<name of the file>.png`, or into the folder of `--out`. From left to right it is the whole file. At the top is the wave of each channel, below it the strength of each pitch from 20 Hz (bottom) to 20 kHz (top). A red line marks every step, gap, clip and value that is not a number. Where they follow closely on each other, the lines are at both ends and a red band runs below each wave between them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/listen-en-dark.svg">
  <img src="images/figures/listen-en-light.svg" width="760" alt="Five faults and how each is told from a good sound. A step does not join, while the start of a drum only bends or gets louder. A gap stops at full level, while the end of a note fades. Clipping runs into a flat top, while a slow wave turns around. DC stays on one side in every second. A shift shows when the two files are laid over each other.">
</picture>

**The sound of the product.** Without `--file`, sounds go through the finished plugin. Run `volund forge` first. `--set drive=12 shape=Hard` gives parameters other values than the default, as in `look`. It plays at 48 kHz, and with a template it takes 1 to 2 seconds.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/probe-en-dark.svg">
  <img src="images/figures/probe-en-light.svg" width="760" alt="Six sounds that go into the product, and what is read from what comes out. 1 kHz tells the level, the distortion and the harmonics. 31 pitches tell the frequency response. A high tone tells the aliasing, which is harmonics that come back at half the sample rate. One sample tells the latency and the reverb. A sound that is quiet, loud and quiet again tells attack and release. Silence tells the noise that the product makes itself.">
</picture>

| What | In `--json` | How it is measured |
| --- | --- | --- |
| Settings | `settings` | Every parameter with its value, as the window shows it |
| Level | `level` | 6 seconds of pink noise at −18 LUFS: `in_lufs`, `out_lufs`, `true_peak_dbtp` |
| Left and right | `sides` | How alike the two sides of that noise are, before (`in_alike`) and after (`out_alike`) |
| Distortion | `sine_1k_-18`, `sine_1k_-6` | 1 kHz at −18 and −6 dBFS: `out_dbfs`, `harmonics_db` from the 2nd to the 10th, all of them together in `thd_percent`, and in `rest_db` everything else that comes out. In dB below the tone |
| Frequency response | `response_db` | A sine of −18 dBFS at each of 31 frequencies, 3 in each octave. The image has 12 in each octave, unless the sound goes on for more than half a second |
| Aliasing | `alias_db` | 7 kHz at −6 dBFS: what comes out where the harmonics above half the sample rate come back, up to the 60th |
| Intermodulation | `intermod_db` | 19 and 20 kHz, each at −12 dBFS: the 1 kHz that comes out |
| Latency | `latency_samples` | What the product reports |
| Pulse | `pulse` | One sample of 0.5: when something comes out (`first_sample`), when the largest (`largest_sample`), when the rest is 60 dB down (`falls_60_db_ms`, `null` after 20 seconds), and up to 8 `arrivals` that are at least 5 ms apart. The time of the latency is counted too. If nothing comes out, as when the product keeps only every tenth sample, the numbers are `null` |
| Loud and quiet | `swing` | 1 kHz that jumps from −30 to −6 dBFS and back: how much each is turned up or down (`quiet_db`, `loud_db`), and how long it takes for 63 % of the way in dB (`attack_ms`, `release_ms`) |
| Noise | `noise_dbfs` | What comes out of silence |

- `null` means that there is nothing: silence, or less than −120 dB of the tone. Times are `null` if there is no change to measure.
- A harmonic only counts if it stands out from the frequencies next to it. So a reverb or a chorus, whose sound moves, is not taken for distortion.
- An instrument gets notes. `notes` has the keys 45, 57, 69 and 81, each held for 1 second: `wanted_hz`, the pitch that comes out (`hz`, and `cents` away from it), `out_dbfs`, `attack_ms` until 63 % of the level, `release_ms` until 60 dB down, and `harmonics_db`. `level` and `sides` are those of 6 seconds with chords.
- A `note-effect` (5.7) gets the chord C, E and G for 2 seconds, at tempo 120 from the start of the song. `sent` has every note it sends: `at_ms`, `key`, `channel`, `force`, and `long_ms` until it is released (`null` if it is not). There are no images.

The images are `spectrum.png` (1 kHz after the product, or the note A4) and `response.png`, in `build/listen` or the folder of `--out`.

From the template `drive`, shortened:

```json
{
  "volund": "0.1.0",
  "command": "listen",
  "ok": true,
  "summary": "+11.5 dB at 1 kHz, distortion 1.928 % (the strongest is harmonic 3, −34 dB); aliasing at −29 dB",
  "files": { "spectrum": "build/listen/spectrum.png", "response": "build/listen/response.png" },
  "settings": { "drive": "12.0 dB", "tone": "12.0 kHz", "shape": "Soft", "volund.mix": "100%" },
  "rate": 48000,
  "level": { "in_lufs": -18.0, "out_lufs": -7.95, "true_peak_dbtp": -0.32 },
  "sine_1k_-18": { "in_dbfs": -18.0, "out_dbfs": -6.54, "thd_percent": 1.9281, "harmonics_db": { "2": null, "3": -34.3 }, "rest_db": null },
  "response_db": { "20": 11.48, "1000": 11.46, "20000": 7.99 },
  "alias_db": -29.37,
  "intermod_db": -31.06,
  "latency_samples": 0,
  "pulse": { "first_sample": 0, "largest_sample": 0, "falls_60_db_ms": 0.083 },
  "swing": { "quiet_db": 11.94, "loud_db": 6.94, "attack_ms": 0.0, "release_ms": 0.0 },
  "noise_dbfs": null
}
```

`--input a.wav` sends a sound of your own through the product. What comes out goes to `build/listen/a.wav` (32 bits floating point, without the latency, and with what still sounds after the end) and is measured like any finished sound, with the names of `--file`. `difference` says how it differs from what went in. That is given silence up to the same length first, so nothing is said about the end.

`--compare old.clap` does the same with an earlier build and adds what is different in `differences`: `what`, `before` and `now`, the largest difference first. What is not in dB counts by how many times larger it is. So keep a copy of the `.clap` in `build/` before you change the sound.

### 16.2 look

Has the finished plugin draw its own window into a PNG, and returns a list of its parts. It needs neither a DAW nor a computer with a screen. Run `volund forge` first.

| Option | Meaning |
| --- | --- |
| `--set drive=12 shape=Hard` | Parameter values. Defaults if left out |
| `--theme light\|dark` | Background. Both if left out |
| `--zoom 2` | Size, 0.5 to 4 |
| `--page 2` | Which page. The name in `[[page]]` works too. 1 if left out |
| `--places` | Also writes where everything is now to `places.toml`, as `[[place]]` tables to start from (11.2). Not when `volund.toml` already has one |
| `--out <folder>` | Where to put the images. `build/look` if left out |

In `--json`, each of the `parts` has `kind` (the names in 11.1), `param` (id; a meter has `readout`, a button `action`, and a part of your own `own` and `params` instead), `page` (which page it is on; `null` if it shows on every page), `name`, `text` (what it shows now; not for meters and buttons), `x`, `y`, `width` and `height` (where it is seen in the window, in pixels at 100 %), and `scale` (how large it is drawn: that of its `[[place]]`, or what makes everything fit in `ui.size`). The rows of the frame are in `names`. The size of the image is in `width` and `height`.

`words` is all the text that was drawn, so you know what can be read and where without looking at the image. Each has `text` (exactly as drawn), `of` (the id of the part; `null` for the names of the product and the pages), `x`, `y`, `width` and `height` (from the top of the capitals to the baseline, pixels at 100 %), `cut` (`true` if it did not fit and was cut off) and `missing` (how many letters are □ in this image, because neither VOLUND nor this computer has them). Text that is cut off or shown as □ is also reported as a U04 warning, and a part that runs over the edge of the window as a U02 warning.

If there are meters, a sample sound (3 seconds of a drum and three notes) is run through the product, and the image shows how it looks at the end. It is the same image every time.

### 16.3 repeat

Keeps one render of a product in a folder, with everything that decides it, and plays it again in a new process. So someone else can find out on another computer whether the product sounds the same there.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/repeat-en-dark.svg">
  <img src="images/figures/repeat-en-light.svg" width="760" alt="How a kept sound is played again. The folder holds the saved state, the sound that goes in, and the moves and notes. All three go into a product that was just made in a new process. What comes out is compared with the sound in the folder. Then the same product plays something else with other settings, loads the state again and plays the same once more, and that is compared with the first time.">
</picture>

```bash
volund repeat take --record --input a.wav --events events.toml --set drive=12   # makes the folder "take"
volund repeat take                                                              # plays it again and compares
volund repeat take --plugin "First Blade.clap"                                  # with this plugin; no project is needed
```

`--record` makes a folder with copies of what went in (`input.wav`, `side.wav`), what came out (`output.wav`, 32 bits floating point, as the host gets it: with the latency and the tail) and `repeat.toml`. It only writes into an empty or new folder. Without `--record`, nothing is written unless `--out` asks for the sound that came out now, and never over a file that is there.

| In `repeat.toml` | In `--events` | Meaning |
| --- | --- | --- |
| `format` | | The version of this form, 1 |
| `id`, `version`, `engine`, `plugin` | | The product, its version, which sound is in it (chapter 13; empty if that was not known), and `clap` or `vst3` |
| `state` | | What the product saved (chapter 9), in Base64 |
| `input`, `side`, `output` | | Files in this folder. `side` is the side-chain. Without `output` there is nothing to compare with |
| `rate` | | The sample rate. That of the sound that goes in, otherwise 48000 |
| `blocks` | yes | The lengths of the blocks, one after another and from the start again. `[512]` if left out, up to 4096 |
| `from`, `tempo`, `meter` | yes | Where in the song it starts (in samples), the tempo, and the meter as in `[3, 4]`. 0, 120 and `[4, 4]` if left out. The song is playing |
| `moves` | yes | `[sample, knob, value]`, in the order of time, from sample 1. The knob is its number in `volund.lock`; in a project, its `id` works in `--events` too. The value is the position from 0 to 1, or which step it is, from 0. It jumps there at exactly that sample |
| `notes` | yes | `[sample, key, force]`, on the first channel. Force 0 lets the key go |
| `length` | yes | How long it is, in samples, for a product without an audio input |
| `tail` | yes | How long it goes on after that. If left out, as long as the product says, up to 20 seconds |
| `lead` | yes | How many samples at the start are played but not compared. 0 if left out |

Not in it: pedals, pitch bend and the movements of each finger, the window, a tempo that changes, and other plugins. How plugins are connected is for the DAW to keep. A product that makes no sound (5.7) cannot be kept.

| `result` | Exit code | Meaning |
| --- | --- | --- |
| `recorded` | 0 | The folder was made |
| `same` | 0 | Every sample after `lead` is the same to the last bit |
| `different` | 1 | `difference` says where and by how much, as for two files (16.1); its `first_bit` is the first sample that differs |
| `not_compared` | 0 | It plays, but the folder has no `output`, or both sounds are nothing but silence |
| `cannot_play` | 1 | Another product, a state that does not load, a knob that is not there, a rate that does not fit |

- A suite is one file with several products. `--record --plugin` needs `--id` to know which one. Afterwards, the folder says it.
- Before it plays, it makes sure that the plugin and the state are of the product named in `id`. Only products made with VOLUND can be told apart, so others are refused.
- `sources` says whether the source of the sound is the `same` as when it was recorded, `different`, or `unknown` (chapter 13). It helps to find the reason and decides nothing.
- `reloaded`: the same product then plays noise with other settings, loads the state again without being stopped, is reset, and plays the same once more. If that is not the same as the first time (`different`), something that decides the sound is neither saved nor cleared, and the exit code is 1. Knobs with `restart` keep their values for this.
- `silent` is `true` if nothing but silence came out after `lead`. That would be the same whatever the product does.
- The replay memory (8.3) is off, and a `Job` of the product waits for its answer, as in a bounce.
- A folder can come from anyone. The names in it must be files inside it; no plugin is opened because the folder says so; nothing is sent anywhere.

### 16.4 gather

Puts the results of several systems side by side, one table for each product. `temper` tests on one computer; a CI has one report from each of its machines.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/gather-en-dark.svg">
  <img src="images/figures/gather-en-light.svg" width="760" alt="How the results of several systems are put side by side. Each system writes its own report. If a check failed somewhere, the product failed. Otherwise it is asked whether everything is there and about the same thing: the source of the sound, the songs, the systems and the formats. If not, or if the songs were skipped, the product stays undecided. Otherwise it is bit-identical if the songs were so on every system, and within the limit if they were not.">
</picture>

```bash
volund temper                                             # on every system. Keep build/temper/report.json
volund gather reports/ --expect linux-x86_64 macos-aarch64 windows-x86_64
```

Each word is a report or a folder; in a folder, all the reports in it and in the folders inside are read, and other files are passed over. `--expect` names the systems that have to be there, as `<system>-<cpu>`. Without it, nobody can know that one is missing if no other report tells.

| `result` of a product | Meaning |
| --- | --- |
| `bit_identical` | On every system and in every format, the songs on record (S14) were the same to the last bit, and no check failed |
| `within_limit` | No check failed, but somewhere the songs were only within the limit |
| `failed` | A check failed somewhere. This is so even if something else is missing |
| `undecided` | It cannot be said. `reasons` says why |

| `kind` of a reason | Meaning |
| --- | --- |
| `failed` | Which check, where, and what was found |
| `missing` | A system, a format or a check that others have is not there, or a report cannot be read |
| `unidentified` | A report does not say which source of the sound (`engine`, chapter 13) or which songs it is about |
| `other_source`, `other_songs` | They are not the same everywhere, so the results are not about the same thing |
| `twice` | There are two reports from one system |
| `skipped` | S14 did not run, for example because nothing is on record yet |

- The exit code is 0 if every product is `bit_identical` or `within_limit`, or if `skipped` is the only reason. Otherwise it is 1.
- `runs` has one row for each system, format and sample rate: how many checks passed, which failed, which were skipped and why, and how the songs were. For people, only the rows with songs or with a failure are shown.
- A report that cannot be read makes every product `undecided`, because nobody knows which one it was about.
- For this, `report.json` says where it is from and about what: `system` and `cpu`, `formats` (all that this system has to have, also those that were not built), and in `products` the `id`, the `version`, the `engine` and `songs` (one number for all the records in `tests/states/`). `engine` is there only if every format has the same. In the result of S14, `same` is `bits` or `limit`.

### 16.5 assets

A sound with a `[[file]]` (6.6) is the same on another computer only if the recording is there too. `assets` says which files a saved sound needs, and how it is with each. Neither the product nor its project is needed.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/needed-en-dark.svg">
  <img src="images/figures/needed-en-light.svg" width="760" alt="Each file that a saved sound names is looked for, without its product. It is where it was, with the same contents: the same. The same contents are in the folder of --in: moved, and it has to be chosen again. Something else has its place: changed. It is nowhere: missing. The list tells the name, the length and the SHA-256, and never the folders">
</picture>

```bash
volund assets kick.vstpreset                 # is everything here?
volund assets kick.vstpreset --in samples/   # and look for what was moved in this folder and those inside it
```

`<file>` can be anything that has what a product saved (chapter 9) inside, as it is or in Base64, also with something else around it: a preset or a project of a DAW, or a `repeat.toml`. Everything in it is found, each once. Projects that are compressed cannot be read; save the sound as a preset then.

| `state` | Exit code | Meaning |
| --- | --- | --- |
| `same` | 0 | It is where it was, with the contents that were saved |
| `moved` | 0, with a warning | The same contents are in the folder of `--in`, and `now` says where. The product is silent until it is chosen again |
| `changed` | 1 | Something else has its name and its place |
| `missing` | 1 | It is not there |
| `unreadable` | 1 | It is there but cannot be opened, so nothing was compared |
| `unknown` | 0, with a warning | It is there, but the sound was saved before it had been read, so there is nothing to compare with |

`--json` has `products`, each with `id`, `version` and `files`. The same list comes from CLAP: `get_extension()` with the name `volund.assets.1` returns this.

```c
typedef struct volund_assets {
    void *self;
    uint32_t (*list)(void *self, char *to, uint32_t room); /* the length, without the 0 */
} volund_assets;
```

`list` writes JSON (`{"files":[…]}`) in UTF-8 with a 0 at the end. If it does not fit into `room`, nothing is written; call it again with more room than the length it returned. While a file is being read, the length can change from one call to the next, so use the length that came with the text. Main thread. It works with and without a window, and whether or not the sound is running.

| Of each file | Meaning |
| --- | --- |
| `id`, `name` | Which `[[file]]` it is: what it is for. `name` only from CLAP |
| `source` | `external`: not inside the plugin. What is inside goes with the plugin and is not listed; the record (chapter 13) tells whether two plugins have the same |
| `file`, `size`, `sha256` | Its name without the folders, its length, and its contents. The last two only if it has been read before |
| `state` | As above. From CLAP never `moved` or `unknown`; `missing` also stands for a file that cannot be opened, and `unreadable` for one that the product cannot play (`why` says why). There are also `empty` (nothing was chosen) and `reading` (ask again) |
| `without` | What the product does without it: `silent`. Nothing else is played instead |

- Where a file was is never told, neither in the list nor in a message, because folders often have the name of a person.
- It only reads. Nothing is copied, fetched or sent, and nothing takes the place of a file that is missing. Who may hand a recording on is for its owner to say.
- What was saved can come from anyone. So a place that is not a file is not read, and on Windows none on another computer, which would sign in there.
- VST3 and AU have no such list for the host. `volund assets` reads what they saved.

## 17. Connecting AI

### 17.1 The guide for AI agents

`docs/ai.md` (Japanese: `docs/ja/ai.md`). Up to 300 lines and complete in a single file. The `AGENTS.md` that `volund new` creates points to it.

Automatic tests (`tests/guide.rs` and `tool/tests/guide.rs`) check the following every time, because an outdated guide would have an AI use features that are not there.

- The example passes every check when it is made by following the steps in the guide.
- The lists of settings, commands and check codes are the same as in the current tool.

The documents are inside `volund` as well. You always read the text for the version you are using, and nothing goes over the network.

| Command | What it prints |
| --- | --- |
| `volund docs` | The chapters of the six books |
| `volund docs guide` | A whole book. `guide` is the guide for AI agents, `parts` the DSP parts, `window` the window parts, `looks` more names for look, `blueprint` how to write a blueprint, `spec` this specification |
| `volund docs spec 5.5` | Only that chapter. With `5`, 5.1 and the rest come along |
| `volund docs hold` | The places with that word |
| `volund docs spec tail` | Searches inside one book |

- A search prints, chapter by chapter, only the table rows, list items, paragraphs and examples that have the word. The description of a setting or a check comes first, then headings, then the running text. It prints up to 8 chapters, then says how many are left and how to narrow them down.
- With several words, it prints only the places that have all of them. Letters and digits are matched as whole words (`hold` does not find `threshold`).
- If nothing is found, it ends with exit code 2 and suggests a similar spelling if there is one.
- In `--json`, `docs` has `books` (`name`, `title`, `chapters`) for the list, `id`, `title` and `text` for a chapter, and `count` and `found` (`id`, `title`, `text`) for a search.

### 17.2 volund mcp

- It runs over the standard input and output of MCP. It offers 5 tools: `check`, `forge`, `temper`, `listen` and `look`. They return the same thing as `--json`.
- It touches only the product folder given with `--root`. Paths that point outside are refused.
- Errors return the kind, whether it is worth trying again, and an explanation.
- `seal`, `ship`, `check --break` and `temper --record` are not offered.

### 17.3 The connection to the user's AI

| Rule | Details |
| --- | --- |
| How it starts | The user turns on a switch in the window. It is off by default and goes back to off when the DAW closes |
| How it connects | Through an endpoint that only the same user on the same computer can open (a named pipe on Windows, a UNIX socket elsewhere). No network port is opened |
| What can be read | Names, help texts, ranges and current values of the parameters, and measured numbers |
| What cannot be read | The sound itself, track names, file locations, licenses |
| What it can do | "Suggest" a set of values. One at a time, gone after 10 minutes |
| Who decides | The user, who switches between the original and the suggestion while listening, and then presses "Keep" or "Discard". Even after "Keep", one step takes it back |
| On stage | With "Lock" pressed, no suggestions are accepted either |

For the AI app on the other side, `ship` includes a small relay program.

### 17.4 Only for people

`ship --publish`, `check --break`, `ship` with relaxed limits, and a `temper --record` that changes the sound of songs from previous versions go ahead only when someone types the given text at an interactive terminal. If there is no terminal, they stop with exit code 5. To release from an automatic build, use the approval feature of that service and pass the mark of approval in an environment variable.

## 18. The sheath

### 18.1 Swapping

1. `volund live` puts the sheath into the plugin folder of the current user.
2. When a file changes, only what changed is built, and written to a file with a different name.
3. The sheath loads the new inner plugin, copies the settings and moves over in 20 ms from the next grid cell.
4. The old inner plugin is put away. Its library is not unloaded (leftover cleanup code would crash).

If parameters were added or removed, the host is asked to restart. AAX cannot add or remove parameters while running, so the window asks the user to insert the plugin again.

### 18.2 Isolation

| Item | Value |
| --- | --- |
| Unit of a child process | One per product. Used with `--isolate process` |
| Limit when waiting on the spot | Half the block length, at most 2 ms. After that the dry signal with the latency compensated is output, and the window shows how often it happened |
| When running one block late | The largest block length is added to the reported latency |
| When it counts as frozen | After 1 second without an answer |
| Restarting | Automatic. After 3 crashes in 60 seconds it stops and shows a button in the window |
| Settings that are restored | The latest parameters, which the sheath holds, and the data saved last |
| Record | The place of the crash and the version of the product. It stays on the computer and is not sent anywhere |

## 19. Signing and shipping

### 19.1 Environment variables

| Name | Used for |
| --- | --- |
| `VOLUND_AAX_SDK` | Location of the AAX SDK |
| `VOLUND_MAC_CERT_P12`, `VOLUND_MAC_CERT_PASSWORD` | Developer ID certificate (Base64) and its password |
| `VOLUND_ASC_KEY_ID`, `VOLUND_ASC_ISSUER_ID`, `VOLUND_ASC_KEY_P8` | App Store Connect API key for notarization |

For Windows and AAX, you write the commands that sign and verify in the settings. `{file}` is replaced. Write secrets as the names of environment variables.

```toml
[sign.windows]
command = "signtool sign /fd SHA256 /tr https://timestamp.example.com /td SHA256 {file}"
verify  = "signtool verify /pa {file}"
```

### 19.2 What you get

```text
dist/1.2.0/
  First-Blade-1.2.0-macOS.pkg
  First-Blade-1.2.0-Windows.exe
  First-Blade-1.2.0-Linux.tar.gz
  latest.json                  version, date, and size and SHA-256 of each file
  THIRD-PARTY-NOTICES.txt      full license texts of everything used
  CHANGES.md
  seal.json                    results of signing and verifying
  temper.json                  results of the checks
```

Nothing ships that has not passed every check of `temper`, whose signature has not been verified, or that was made with `live`.

## 20. License activation and updates (optional)

Included only when you write `[license]`.

| Item | Meaning |
| --- | --- |
| `tag` | The first line of a license file. `VOLUND-LICENSE 1` by default. If you have already issued licenses, use their text |
| `folder` | Where it is kept |
| `keys` | Public keys. They are numbered and there can be several (so that keys can be replaced) |
| `server` | The server for activation and update checks |
| `products` | The names that unlock this product |

- The signature is Ed25519. Verifying it needs no network.
- The value that identifies a computer is a salted hash. The original number is not sent.
- Information about updates is signed too. Only a version that has been verified and is newer than the current one is announced.

## 21. Compatibility promises

| What | During 0.x | From 1.0 |
| --- | --- | --- |
| The saved format, presets, `volund.lock`, records of songs (`tests/states/`) | What 0.1 made can always be read | the same |
| Numbers | Never change | the same |
| The message format of the recording switch | Only grows | the same |
| The API of the `volund` crate (except `glue` and `view`), the JavaScript API, `volund.toml` | May change. The changes and how to adapt are written down | Changes only with a new major version |
| Items of `--json` | Only grow | the same |
| Everything else (`src/`, the text exchanged with the page) | No promise | No promise |

## 22. Supported systems

| OS | Where the plugins run |
| --- | --- |
| Windows | 10 and later (x64), 11 and later (ARM64) |
| macOS | 11 and later, on both Apple silicon and Intel |
| Linux | glibc 2.17 and later (x64, ARM64). The light window uses X11. There is no AAX or AU |

- The free window (11.4) uses WebView2 on Windows, WKWebView on macOS, and GTK 3 with WebKitGTK on Linux.
- To make products you only need Rust 1.91 or later. On any OS you can build for any OS (chapter 13).
- Install `volund` with `cargo install --git https://github.com/kajisho5/volund`. Only for this step, building `volund` itself, you need the linker Rust normally uses (gcc on Linux, the Xcode command line tools on macOS, the C++ components of Visual Studio on Windows).
- AAX is not available on Windows on ARM (the current clap-wrapper cannot build it).
- What has been confirmed is building for the system itself and passing the checks, on Windows, macOS and Linux PCs, x64 and ARM64 (machines from GitHub). Only Linux has been tried in a DAW. Building for the other systems has only been tried on a Linux PC: Windows x64 was tested on Wine, and Linux ARM on a CPU emulator (QEMU). Those files have not been run on real Windows or macOS yet.

## 23. Limits

| What | Limit |
| --- | --- |
| Parameters | 1,024 |
| Outputs besides the main one | 15 |
| Side-chains besides the first one | 3 |
| Saved data | 64 MB |
| Presets | 256 KB |
| Replay memory | 256 MB in memory, 4 GB on the SSD (totals for all plugins; 8.3 says what works today) |
| One message from the window | 1 MB |
| All files of the window | 16 MB |
| Terminal output | 60 lines |
| Suggestions from an AI | One at a time, for 10 minutes |

## 24. The library for other languages (`volund library`)

The DSP parts of `volund::dsp`, for programs that are not made with VOLUND: a game, an app, a script, a tool, a plugin made in another way. They can be written in any language that can call C. The command works in any folder and needs no project.

```bash
volund library                                # for this computer
volund library --target windows macos linux   # or all
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/library-en-dark.svg">
  <img src="images/figures/library-en-light.svg" width="760" alt="There is one code for the DSP parts. A product in Rust, the library that is loaded and the library that is built in all make the same sound, down to the bit. Every name inside the last one begins with volund_, so the sin of the program stays its own">
</picture>

| In `build/library/` | What it is |
| --- | --- |
| `volund.h` | The header, for C and C++. It says what each function does, with the ranges and the units |
| `linux/libvolund.so`, `macos/libvolund.dylib`, `windows/volund.dll` | The library that is loaded when the program runs |
| `windows/volund.dll.lib` | What the linker wants in place of the DLL |
| `linux/libvolund.a`, `macos/libvolund.a`, `windows/volund.lib` | The library that is built into the program |

The folders for ARM are `linux-arm` and `windows-arm`. The files for macOS hold both kinds of CPU.

```c
#include "volund.h"

static volund_ladder *cut;

/* Once, before the sound starts. volund_free(cut) gives the memory back */
void prepare(double rate) {
    const volund_setup setup = {rate, 2, false, false}; /* rate, channels, offline, live */
    cut = volund_ladder_new(&setup);
    volund_ladder_set(cut, 1800.0f, 0.3f);
}
/* Again and again, on the audio thread */
void process(const float *const *in, float *const *out, uint32_t frames) {
    volund_ladder_run(cut, in, out, frames);
}
```

- Whole programs in C++, Python and Swift are in [examples/library](../examples/library). They all write the same file.
- **The sound is that of a product in Rust, down to the bit**, in every language, on every system and CPU, and however it is divided into calls. For the parts that move with the song, `volund_at()` says where in the song the next sample is.
- `_new` takes the memory and `volund_free()` gives it back. No other function takes memory or waits, so all of them can be called on the audio thread. One part is for one thread at a time.
- `in` and `out` point to one pointer for each channel, and can be the same. Where there is NULL, there is silence, or nothing is written.
- What cannot be is taken gently. Values out of range are brought into it, and numbers that are not finite count as 0. If a setup is not possible or the memory is not enough, `_new` returns NULL, and a part that is NULL does nothing. If something goes wrong inside VOLUND, the function returns and the program goes on.
- Every name that the static library shows begins with `volund_`, also those of the math functions (7.5 of the design document) and of the standard library of Rust that it brings. So the program keeps its own `sin`, and it can hold another library in Rust. `volund library` stops if any other name is left.
- Give the linker the whole path of the static library, as in `build/library/macos/libvolund.a`. With `-lvolund`, macOS and Linux take the one that is loaded, because both are in the same folder.
- With the static library, a program for Windows also needs `ntdll.lib` and `synchronization.lib` from the Windows SDK. On macOS and Linux nothing else is needed.
- Not in the library: `Voices` (it holds a voice written in Rust), the window, the replay memory and `Job`. `volund_convolution` keeps the sound it was made with; to change it, make a new one on another thread.
- Confirmed on Linux with the programs above and with GCC and Clang, and with the static library in a program for Windows on Wine. The automatic tests run them on machines from GitHub.

## 25. A program without a DAW (`forge --format app`)

A product can also be a program that is opened like any other: an effect for a microphone or a guitar, or an instrument for a keyboard. It has the window of the plugin, and it is the same code, so the sound is the same down to the bit.

```bash
volund forge --format app                              # for this computer
volund forge --format app --target windows macos linux # or all
```

Add `"app"` to `formats.build` first. For a product with 4 knobs it is 1,326 KB (Linux, x64). The plugin is 1,293 KB.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/alone-en-dark.svg">
  <img src="images/figures/alone-en-light.svg" width="760" alt="A product has the same window and makes the same sound in a DAW and as a program. The program opens the sound devices and the keyboard by itself, and keeps what you set in a file of its own">
</picture>

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| What you get | `build/app/Name.exe` | `build/app/Name.app` | `build/app/Name` |
| Sound | WASAPI, shared with other programs | CoreAudio | ALSA, and through it PipeWire, PulseAudio and JACK |
| MIDI | winmm | CoreMIDI | ALSA |
| The folder with what you set | `%APPDATA%\<maker>\<product>` | `~/Library/Application Support/<maker>/<product>` | `<maker>/<product>` in `$XDG_CONFIG_HOME`, or in `~/.config` |

It begins with the usual output of the system, no input, and all MIDI devices. The input is off until someone chooses one, because a microphone next to a loudspeaker howls.

The devices are chosen in the row below the window, which only the program has:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/foot-en-dark.svg">
  <img src="images/figures/foot-en-light.svg" width="760" alt="What each action does in the row below the window. Pressing a column opens its list in the place of the knobs. Choosing a device plays through it. Escape, or a press elsewhere, closes the list and changes nothing">
</picture>

| Column | What it says, and what can be chosen |
| --- | --- |
| Output | Where the sound goes: `Default`, which follows the system, or a device |
| Input | Where the sound comes from: `None`, or a device. Not there for an instrument |
| MIDI | `All`, `None`, or one device. Only for products that take notes |
| Rate | Samples per second: `Default`, or one from 44.1 to 192 kHz |
| Delay | How long the sound waits in the output device. It can only be read |

- What is chosen plays at once and stays chosen the next time. If a device cannot be opened, or not at that rate, it stays as it was. The column says for 4 seconds what could not be, and why.
- A chosen device that is not plugged in is shown in the alarm color, with "Not plugged in" above its name. Nothing else in the row ever takes that color.
- It works with the keys alone: Tab goes on from the knobs to the columns, Enter opens the list, the arrows and Enter choose, Escape closes it. Screen readers find the columns too (11.7).
- In a window too narrow for all columns side by side, Rate and Delay go into a second line. The row belongs to the size of the window: it grows and shrinks with it.

The same can be said on the command line, and the length of the blocks only there:

| Option | What it chooses |
| --- | --- |
| `--output NAME` | Where the sound goes: `auto`, or a device |
| `--input NAME` | Where the sound comes from: `none`, or a device |
| `--midi NAME` | `all`, `none`, or one device. Only for products that take notes |
| `--rate HZ` | Samples per second, from 8000 to 768000, or `auto`: what the device is set to |
| `--frames COUNT` | How many samples are computed in one go, from 16 to 8192, or `auto`: 256. The device may allow only some of them. The program says what it got |
| `--list` | Shows the devices and ends |
| `--help`, `--version` | |

- A device is meant by its id, by its name, or by a part of its name that no other has. What is chosen stays chosen the next time. With an option that cannot be, the program says why and ends with exit code 2.
- The knobs, the size of the window and everything else that a DAW would save with the project (chapter 9) are kept, 2 seconds after a change and at the end. Someone who ends the program with Ctrl+C can lose the last 2 seconds.
- If a device is pulled out, the program goes on with the usual one, without input, and returns to the chosen one once it is there again. If only the input is pulled out, the output stays as it is. If the user chooses another usual device in the system, it follows. It looks every 2 seconds.
- If the input and the output are two devices, they have two clocks, and none runs exactly like the other. A small supply is kept in between: one block of the input and 2 ms. Once a second at most, some samples are left out or played twice, faded over 128 samples. Between two such places the sound goes through without a change. On Linux and macOS, one device for both needs none of this. On Windows the input always goes this way.
- Notes are played one block late, always by the same time, so a rhythm stays even. When another MIDI device is chosen, or one is pulled out, the notes that are held end.
- There is no song. Effects that follow the tempo get 120 beats per minute, and playback counts as stopped.
- A device with one channel gives the same to left and right, and plays the middle of both. Of a device with more than two, the first two are used.
- On macOS, the system asks for permission the first time an input is used. On Windows, a terminal does not wait for a program with a window, so what `--list` says comes after the next prompt.
- With `--no-window` (chapter 13), it runs without a window until it is ended. That suits a small computer without a screen.
- `temper` tests the plugin, which has the same code for the sound. In the automatic tests, a program and a plugin play the same sound through the driver of Linux, and not one bit may differ.
- Not yet: ASIO, a device used alone, more than two channels, and suites. In a suite, `app` is skipped.
- Confirmed: on Linux with ALSA, and the program for Windows on Wine, both with the mouse and with the keys. On Windows and macOS themselves, only that it lists the devices, opens its window and ends when that is closed, and on Windows that the keys go to the window, on machines from GitHub. Nobody has listened to it there yet.

## 26. Parts in a window of your own program (`volund::surface`)

A program in Rust can show VOLUND's parts in its own window, and a page can show them in a browser. This is not a plugin: there is no `volund.toml`, no parameter and no DAW. The flow is in the figure of 11.3 in the design document.

```toml
[dependencies]
volund = { path = "path/to/volund", default-features = false }   # the folder of VOLUND
```

```rust
use volund::draw::*;
use volund::surface::{DARK, LIGHT, Surface};

let mut level = Surface::new(Level::new("Threshold"), LIGHT, 1.0); // Level is a part of your own (docs/window.md)

level.touch(touch);                          // something happened
let moves = level.step(seconds);             // true: once more at the next picture
if let Some(area) = level.paint(&mut pixels) {
    show(&pixels, area);                     // only this part has changed
}
```

| You call | What it does |
| --- | --- |
| `Surface::new(part, theme, zoom)` | One part and its picture. `theme` is `LIGHT` or `DARK`. `zoom` is 1 at 100 %, from 0.25 to 8. What is outside is brought into the range |
| `size()` | Width and height in pixels. Ask before each `paint()`: a part can change its size at any time, and its picture follows |
| `look(theme, zoom)` | Other colors or another zoom. Everything is painted the next time |
| `piece()`, `change(work)` | Reads the part, and changes it from outside |
| `touch(touch)` | The mouse, a finger or the wheel, in pixels at 100 %: divide the places in the window by the zoom. `from`, where the press began, is filled in for you |
| `key(key, fine)` | true if the part used the key. If not, it is yours |
| `leave()` | The window lost the focus, or the system took the press away. The press ends, and what may still come of it is ignored |
| `grabs(at)` | Whether a press here belongs to the part. If not, a finger may scroll what is behind |
| `turn_off(true)` | Drawn faint, without touches and keys |
| `hear(sound)` | Sound for a part that shows it |
| `step(seconds)` | Moves time on. false: nothing has to be done until something happens |
| `paint(pixels)` | Paints what has changed and says where. `None`: nothing has. `pixels` is the whole picture, row by row, and stays yours from one call to the next. Each is `0xffBBGGRR`, which is red, green, blue and 255 in memory, as a canvas takes it. It panics if there is too little room |
| `add_typeface(file)` | The bytes of a TrueType or OpenType file (`.ttf`, `.otf`, `.ttc`), for letters that VOLUND does not have. It is asked before the typefaces of the computer (11.6), and of several, the newest first. Call it before the first picture, or `look()` afterwards. false: it cannot be used, because it is cut short or of a kind that is not read. It stays in memory until the program ends |

- **Write `default-features = false`.** It leaves out the feature `plugin`: the sound, the formats and the windows. Without it, the `sin`, `pow` and the other math functions of VOLUND (D16 in the design document) take the place of those of the system in your whole program, and its own numbers can change in the last digit. In a plugin that is what makes the sound the same everywhere.
- The promise of chapter 21 holds for `volund::surface` and `volund::draw`. `volund::view` is hidden and may change at any time.
- `Knob`, which goes with a parameter, is only for products. Here the part holds its value itself.
- One `Surface` is one part. A window with several of them has several, and the program says where they go.
- A panic in a part is not caught here. In a product it is (11.2), because it would take the DAW down.
- The same calls give the same picture, in every pixel.

**In a browser.** `cargo build --release --lib --target wasm32-unknown-unknown` builds it without any other tool, after `rustup target add wasm32-unknown-unknown`. It needs `default-features = false`, since nothing else of VOLUND can be built for a browser. That the picture is right in a browser says nothing about the sound.

- The file asks for nothing from the page. The page calls the functions you write, and copies the pixels to a canvas.
- There are no typefaces of the computer. Letters that are neither in VOLUND nor in a typeface from `add_typeface()` are shown as □. WOFF and WOFF2 cannot be read.
- A panic ends the page's program.

[examples/surface](../examples/surface) is a whole example: one control as a program that writes its pictures to files, and as a page. The page takes 264 KB, with the letters of Europe.

- Confirmed: in the automatic tests on Linux, both are built outside of the repository, and 8 pictures are compared: pressed and dragged, without the focus, in the dark colors, at 200 %, in another size and with Japanese letters. Not one value differs. The page is run with Node there. On Windows and macOS, only the program is run. In Chromium on Linux it was also tried by hand, with the mouse, in both colors and with a typeface. Other browsers and phones have not been tried.
- Not yet: text from an input method, the middle and right mouse buttons, and what a screen reader needs.
