# VOLUND design document

Status: **approved** (2026-12-22). The look of the standard parts was decided on 2026-12-24 (11.2)
The details are kept separately in the [specification](spec.md).

How this is written: decisions are simply stated. Facts that were looked up and verified are marked "confirmed", expectations "estimate", and things not looked into yet "not confirmed".

## 1. What VOLUND is

A framework that takes an audio plugin all the way through "make → test → sign → distribute" with one tool.
From one code base and one computer, you should be able to make CLAP, VST3, AU and AAX for every OS. The result sounds bit-identical on whatever computer it runs (7.5). Rust, Apache License 2.0.

A pillar of the design is that whether a person or an AI makes the plugin, it can be checked in the same way with the same tools.

The promise to the people who use the plugins is **"zero latency while recording, almost zero computation while mixing"**. The latency, computation and memory a plugin adds are reduced from the design up (chapters 7 and 11).

The other promise is **"you don't have to trust the maker; you can check for yourself"**. The people who use a plugin can find out on their own computer what it does (chapter 14).

The name comes from the legendary smith who made famous swords. The names of the commands follow the forge too.

| Command | Alias | What it does |
| --- | --- | --- |
| `volund new` | | Creates a project from the template |
| `volund check` | | Checks only the settings and the numbers, in seconds (needs neither a compiler nor an SDK) |
| `volund forge` | `build` | Forge: builds every format |
| `volund live` | `dev` | Swaps in the code you changed while the DAW stays open |
| `volund temper` | `test` | Temper: checks the sound, safety, window and formats |
| `volund listen` | | Turns sound into numbers and pictures (ears for an AI) |
| `volund look` | | Turns the window into an image (eyes for an AI) |
| `volund explain` | | Takes the code of a check and shows the cause and the fix |
| `volund docs` | | Looks up the documents for the version of the tool, by chapter or by word |
| `volund assay` | `inspect` | Assay: finds out from the file itself what a plugin is able to do. Works on plugins by other makers too |
| `volund mcp` | | Connects VOLUND as a tool for AI apps |
| `volund seal` | `sign` | Seal: signing and notarization |
| `volund ship` | `release` | Ship: makes the installers and the update information |
| `volund doctor` | | Lists missing tools and how to install them |

## 2. Problems to solve

| Problem | VOLUND's answer |
| --- | --- |
| Every format has its own manners | You write the DSP once. VOLUND takes care of the differences between formats |
| You need a computer and development tools for each OS | All you need is Rust. One computer builds for every OS (D15) |
| AAX is a world of its own | It is included from the start: fixed numbers, checks in advance, and the features that are missing (chapter 9) |
| Bugs in the sound are first found in the user's DAW | 52 checks come with it from the start (chapter 12) |
| Bugs in which the block size changes the sound appear again and again | The design does not let them happen (chapter 7) |
| The same product sounds slightly different on Windows and Mac | VOLUND has its own math functions, so the sound is bit-identical everywhere (7.5) |
| An update breaks the automation and saved settings of the users | The tool manages the numbers, and a breaking change stops the build (chapter 8) |
| You reopen the DAW after every change, and a crash takes the DAW down | Code is swapped while the DAW stays open, and the inner plugin runs in a separate process (chapter 10) |
| The same computation is repeated every time the same passage plays | From the second time on, the remembered result is returned (7.2) |
| Opening a window takes a lot of memory | A window made of the standard parts is drawn without a browser (11.1) |
| Sound is late while recording | One switch takes the added latency of everything to 0 (7.3) |
| Signing, notarization, distribution and updates are built by hand each time | Two commands do it (chapter 15) |
| You cannot tell what a plugin by an unknown maker does behind your back | The people who use it can check for themselves (chapter 14) |
| An AI says "done" without being able to hear the sound | Sound and window become numbers and images, so the AI can check and fix its own work (chapter 13) |

## 3. Conditions for passing

| # | Condition | How it is checked |
| --- | --- | --- |
| G1 | The example plugin is short: up to 40 lines of DSP, 50 of settings and 15 for the window | Counting lines (without blank ones) |
| G2 | Product code contains not a single branch by format | A search finds 0 |
| G3 | The checks really work: for each one there is an example broken on purpose, and all of them are found. 0 false alarms on the healthy examples | Automatic tests |
| G4 | AAX is really usable: inserting, automation, saving and reopening, export, side-chain, latency compensation and bypass all work in the developer version of Pro Tools | A person fills in a checklist |
| G5 | No waiting: changing one line of the example is heard within 3 seconds, with the DAW open | Measurement |
| G6 | Nothing is dragged down: when an isolated inner plugin is made to crash, the host keeps running and the sound is back within 1 second | Automatic tests |
| G7 | Ready to distribute: verified signed installers, update information and a list of third-party licenses come out in one go | Automatic tests |
| G8 | Works for real: 3 existing products are moved over, and the difference from before is below −120 dBFS | Comparing the sound |
| G9 | An AI can do it alone: given only the guide for AI agents and VOLUND, it brings 8 or more of 10 tasks to a passing `temper --quick` without a person fixing anything | Measured with the task collection (`evals/`) |
| G10 | It is not all left to the AI: a suggestion from a connected AI can be undone in one step. Before the switch is on, the AI can read nothing | Automatic tests |
| G11 | Light while mixing: the second pass over the same passage takes 1/10 or less of the time of the first. After touching a parameter, the sound is the same as computing alone within 20 ms (200 ms for long reverbs and the like) | Automatic tests |
| G12 | Light windows: a window made only of standard parts adds at most 20 MB of memory and opens within 100 ms | Measured on the 3 OSes |
| G13 | No delay while recording: with the recording switch on, both the reported and the measured latency are 0 samples | Automatic tests |
| G14 | Faster and lighter than what exists: a plugin with the same behavior is also made with the main existing frameworks, and in the same host VOLUND comes out ahead in processing time, opening time, memory, size, and how much the block size changes the sound | Measured at every change that affects speed. Items where it loses are reported with the reason |
| G15 | Can be verified: files made from the same code in different places are bit-identical on the 3 OSes. All of the examples with something planted in them (network traffic, starting another program, writing files, DC, loud ultrasound) are found, with 0 false alarms on the healthy ones | Automatic tests |
| G16 | One computer for everything: on a PC with only Rust installed, one command builds for Windows, macOS and Linux, and each build passes the checks on its OS. It is the same on a Windows, macOS or Linux PC | Automatic tests, and checks on each OS |
| G17 | The same sound everywhere: with the same input and settings, the output is bit-identical on Windows, macOS and Linux, on x86-64 and ARM64. It does not get slower for that | Automatic tests on each OS. Speed is compared with using the OS's functions |

## 4. What it does not do

- Audio processing on the GPU. The sound has to be ready within a few milliseconds and to have the same bits on every computer (G17). Neither can be promised there.
- VST2. Since October 2018, [Steinberg no longer enters into licence agreements for it](https://sdk.steinberg.net/viewtopic.php?p=2616).
- A new standard between DAWs and plugins. It would mean waiting for the DAWs to support it. For the format, VOLUND builds on CLAP.
- Putting an AI's API key into a plugin, or sending the user's sound to the outside.
- Declaring "this is safe". Someone with bad intentions can rewrite VOLUND itself. It shows what it found next to what it could not examine (chapter 14).

Everything else that other frameworks can do and VOLUND cannot is either planned or being made (19.1). Nothing is left out only because it is a lot of work.

## 5. Major decisions

| # | Decision | What was not chosen | Reason |
| --- | --- | --- | --- |
| D1 | The language is Rust. No third-party libraries | C++17 | The compiler stops mistakes such as reading past an array, using something already freed, and threads getting in each other's way. Product code needs no `unsafe`. Rust is also the only tool you need. The first version was in C++17 and was replaced on 2026-12-24 (it is kept in the `cpp` branch) |
| D2 | CLAP, VST3 and AU connect directly through VOLUND's own interfaces. AAX is made from CLAP with clap-wrapper (MIT) | Everything with clap-wrapper; everything by hand | clap-wrapper's VST3 uses about 0.54 MB per instance and passes on only the last of the parameter changes that arrive in a block. In AU it cannot restart while running, and the notice of an offline export does not arrive (both confirmed in v0.16.0). Connecting directly needs only Rust, and AU can be made on a PC without a Mac (D15). AU was first planned with clap-wrapper and was changed on 2026-12-24. For AAX, the missing features are added and also proposed to the original project |
| D3 | `volund.toml` says where the parts go, and a part of your own is drawn in Rust, in the product. HTML of your own is shown in the OS's WebView | Everything in a WebView; HTML that VOLUND draws itself | A WebView uses about 430 MB per window (11.1). VOLUND could only ever draw a part of HTML and CSS, and nobody could tell which. A mistake in `volund.toml` is found by `volund check`, before anything is built |
| D4 | The product is described only in `volund.toml` | Both in tables in the code and in the settings | It can be checked without compiling, and the window, the tables for control surfaces and the numbers all come from the same source |
| D5 | The tool manages the numbers in `volund.lock` | People take care | If a number that has been released moves, the work of the users breaks |
| D6 | The DSP is called on a grid of absolute positions | Passing the host's blocks as they are | Bugs in which the block size changes the sound are prevented by design |
| D7 | Swapping and isolation are both done by one sheath | Two separate mechanisms | Both are the same job: keep the outside and replace only the inside |
| D8 | The tool (the `volund` command) is written in Rust too. The test host and VOLUND itself are inside that one program | Writing it in Python; making the host separately | It installs with one line. The versions of the tool, the checks and VOLUND itself always match. It was first written in Python and was replaced on 2026-12-24 |
| D9 | The AAX SDK is only used as received from Avid by the person who uses it | Fetching it automatically | Nothing with unclear terms gets mixed in (chapter 9) |
| D10 | An AI is treated as one of the users from the start | Making it for people and adding an explanation for AI later | An AI that has no way to check does not notice its mistakes. Ways to check have to be built into the foundation |
| D11 | The same input and settings always give the same result. Audio state lives in storage provided by VOLUND | Leaving it to each product | Remembered results can be returned, and exports and checks can be compared. It is hard to add later |
| D12 | A product that adds latency also has a way of working with a latency of 0 | Leaving it to the DAW | You can record while hearing that sound |
| D13 | Safety is shown in a form that the people who use the plugin can check themselves | A "made with VOLUND, so it is safe" mark | Someone with bad intentions can put that mark on too |
| D14 | Inaudible sound is not stopped but reported. Only DC and output that is almost all ultrasound are removed | Stopping everything below 20 Hz and above 20 kHz | Some music uses low sound you feel with your body, or ultrasound, on purpose. In a prototype that stopped all of it, even products that make low bass in the original code base were called "abnormal" (confirmed) |
| D15 | Builds for every OS are made on one computer. They are linked only with the tools that come with Rust and VOLUND's own list of "names of OS functions and where they are". Check the names used by the Rust standard library on each CPU too | A computer and a development kit for each OS | People without a Mac can build for the Mac. All a person has to provide is Rust, and an AI does not get stuck halfway either. Nothing from the development kits has to be distributed. The result depends less on the computer it was made on |
| D16 | VOLUND has its own math functions (`sin`, `exp`, `pow` and so on) | Using those of the OS | The last digit of the OS's answers differs by OS, version and CPU. In processing with feedback this grows until it is a different sound (7.5). With its own functions, a computer other than the one that made it gives the same sound, and shows the same bugs |
| D17 | The DSP of a product can also be written in C, C++ or Zig. `forge` makes one header from `volund.toml`, with a name for each parameter and a number | Rust only; the same header for every product, with parameters looked up by text while running | People can bring a DSP they already have. A wrong name is a compile error. If the DSP was not compiled again after a change, the number differs, and the product does not start rather than reading the wrong parameter. VOLUND itself stays in Rust, and so does everything a product does not write itself. The DSP parts are the functions of D18, seen only inside the plugin, so there is one code for them |
| D18 | The DSP parts can also be had as a library with C functions, loaded or built in, whose names all begin with `volund_` | Rust only; leaving the names as the compiler makes them | Programs that are not plugins get the same sound. Left as they are, the names of a static library take the place of the `sin` and `pow` of the whole program, and two libraries written in Rust cannot be in one program. `volund library` changes them inside the object files, so nothing but Rust is needed. The functions are few and simple, and each part is one pointer, so any language can call them |
| D19 | Several products can go into one file per format. Each stays a project of its own, and `forge` makes the package that joins them | One project that describes several products; a workspace that the person sets up | A product can be sold alone and in a bundle without being written twice, and with the same ids, numbers and sound. VOLUND, which is most of a file, is in there once: three products of the templates take a third of the space |
| D20 | A product can also be a program that runs without a DAW. It opens the sound and MIDI devices with what every system has, and no library is added | A window toolkit and a sound library from outside; a small host that loads the plugin | The product, its window and the way of its sound are the same code as in the plugin, so there is nothing that could sound different, and still nothing to install but Rust. The input stays off until someone chooses one, because a microphone next to a loudspeaker howls. Two devices with two clocks are joined by a small supply, and not by converting the rate, so that the sound goes through without a change |
| D21 | A program can show the parts in a window of its own, and a page in a browser, through one module: `volund::surface` | Promising all of `src/view/`; a crate of its own for drawing; copying the files | The window of a product can go on changing. The parts stay one code, so a picture in a browser is the one in the plugin, to the pixel. The sound is left out, so the math of the program stays its own, and none of the tests of the sound has to be relaxed for a browser |
| D22 | A curve that moves several parameters is chosen by name in `[[place]]`, and is a part like those of a product (`own`) | One more kind of part with its own way to the DAW; a parameter that holds a whole curve | The DAW sees ordinary parameters, so automation, presets and control surfaces work as before. Grabbing, letting go and recording are the code that is already tested |
| D23 | The recording the user chose is not put into the project. The project keeps its place, its length and its SHA-256, and what is missing or has changed is silent | Putting the sound into the project; playing whatever has the same name now | Nobody passes on a recording without knowing it, and projects stay small. Another sound in its place would be noticed only after the bounce. The price: whoever takes the project to another computer takes the file along |

## 6. The whole picture

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/make-en-dark.svg">
  <img src="images/figures/make-en-light.svg" width="760" alt="volund forge takes volund.toml (product, parameters), src (the sound) and ui (your own window, planned), and makes CLAP, VST3 and AU (AAX is planned). volund temper checks every format, and volund seal and volund ship (planned) sign and deliver it">
</picture>

Inside, while it is running:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/inside-en-dark.svg">
  <img src="images/figures/inside-en-light.svg" width="760" alt="Sound goes from the DAW through the format interface (CLAP, VST3, AU) and VOLUND (grid, knobs, saving, bypass) to the DSP of the product, and back the same way. The second playback turns back at the memory inside VOLUND. The window only exchanges values with VOLUND, and the sound never waits for it">
</picture>

Folders:

```text
src/              what products use: Effect, Block, the parameter types; the promised API is only here
src/runtime/      what is the same in every format: grid, numbers, saving, presets, frame, bridge to the window
src/formats/      interfaces for each format: CLAP, VST3, AU
src/dsp/          optional DSP parts: filters, distortion, level, reverb, modulation, measurement
src/window/       the plugin's window on Windows, macOS and Linux
src/view/         draws the window and its parts. Products reach it as volund::draw, other programs as volund::surface (src/surface.rs)
src/replay/       replay memory (the second pass is not computed)
src/sheath/       the sheath (swapping and isolation)
license/          optional parts: license activation and update notices
tool/             the volund command, with the test host (host/) and the template (template/)
tests/            tests of VOLUND itself, and examples broken on purpose
examples/         examples
evals/            tasks for an AI to solve
third_party/      licenses of the sources of the interface definitions (CLAP, VST3)
```

Not a single byte of a part that is not used goes into the finished plugin.

## 7. The foundation of the DSP

### 7.1 The block size does not change the sound

DAWs hand over audio in all sorts of lengths, such as 64 or 1024. If coefficients and decisions are computed "per block as it arrives", the same song sounds different depending on a setting. In the products VOLUND grew out of, bugs of this kind had to be fixed product by product as well (confirmed).

VOLUND changes the way the code is called.

- The flow of audio is divided into a grid of 32 samples. During playback it is counted from the start of the song, so the same place always has the same division.
- `control()` is called once at the start of each grid cell. Coefficients and decisions go here.
- `process()` handles only the audio. If the DAW's block ends in the middle of a grid cell, it is called in two parts, but `control()` is not called more often.
- Parameter changes take effect at the next grid cell (a delay of at most 31 samples, about 0.65 ms at 48 kHz). VOLUND joins the values in between smoothly.
- Automation lines drawn in a VST3 DAW are followed with a delay of about 0.7 ms at any block size. Only sudden changes are spread over `smooth_ms`. If lines were smoothed as well, they would be about 20 ms late with a setting of 20 ms (measured).

Thanks to this, working memory for 32 samples is enough for a product, and nothing breaks even if a DAW passes a block longer than it promised. Check S01 makes sure this holds.

### 7.2 From the second pass on, nothing is computed

While finishing a song, you play the same passage over and over. If the input and the settings are the same as before, so is the result. VOLUND remembers the result and returns it from the second time on.

1. For each grid cell, a short number (a fingerprint) is made from the incoming audio and the settings.
2. If the row of fingerprints is the same as before, the remembered sound is returned without calling the product.
3. When a parameter moves or the incoming audio changes, it computes in the background, catches up with the current position and moves over smoothly. What it computes is whichever is shorter: onward from where the product was paused, or the most recent audio again from an empty state (for as many seconds as the product answers in `memory()`). Meanwhile the remembered sound keeps playing.

The incoming audio itself is compared, so no cooperation from the DAW is needed. Step 3 is the same idea as "rewind and catch up", which is used in the networking of fighting games.

Results measured with 10 products of the original code base (default settings, Linux, 64 samples at a time):

| What was measured | Result |
| --- | --- |
| Time for one call | 3.5 to 63 µs when computed, about 0.15 µs when returned from memory (64-bit fingerprints, kept in RAM) |
| The same audio through two newly inserted instances | 9 products were bit-identical |
| Stopping and playing again from the start | 7 products were identical, 3 differed |
| Playing from the middle | 7 products were identical within 0.15 seconds. A convolution reverb takes as long as its reverb. 2 products never matched |

As these products were built, it would not work for all of them. So two things are promised from the start.

- After `reset()`, the sound is the same as that of a new instance (check S05).
- `memory()` answers correctly how many seconds back the sound still matters. Computing just that much again gives the same sound as computing all along (check S17).

At first, step 3 was going to "go back to a save point that copies all audio state". It was changed to computing again, so the product's memory does not have to be copied, and products that hold a `std::vector` or the like work too. In exchange, products with a long memory and heavy computation cannot catch up in the promised time and are left out.

Rules and limits:

- An export does not use the replay memory. It always computes.
- It does not work if a plugin earlier in the chain sounds different every time. Then everything is computed as usual.
- Only the result of the product is remembered. Mix, Output and so on are computed every time, so moving them does not stop the replay.
- If you moved a parameter or changed the input at some place the last time, and pass it without that change this time, the expectation is wrong. Until it catches up (within 20 ms), the previous sound plays.
- One minute of stereo takes about 23 MB. Memory is used first, and what does not fit goes to the SSD (the SSD part does not exist yet).

Products that receive or send notes do not use the replay memory. Waiting until the sound had played to skip the check could take longer than the time allowed. The host now checks the note ports first.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/replay-en-dark.svg">
  <img src="images/figures/replay-en-light.svg" width="760" alt="S16 and S18 skip the comparison if the product receives or sends notes. Otherwise the checks continue. S17 compares playback from the middle with playback from the start in either case.">
</picture>

### 7.3 The recording switch

The window of every plugin made with VOLUND has "Record". Press it in one, and all plugins made with VOLUND in the same DAW change to an added latency of 0. They change together even if the makers differ.

- A product that adds latency also provides a way of working with a latency of 0. If that is really impossible, it "passes through while recording", and its window says so.
- The standard DSP parts (oversampling, the limiter and so on) all have a way of working with a latency of 0.
- It is a setting for the moment and is not saved. It is always off when a project is opened.
- In the original code base, 104 of 132 products have an added latency of 0 to begin with (confirmed).

**Only the latency that plugins add can become 0.** The audio interface and the DAW still take their share before the sound reaches your ears. A plugin cannot reduce that.

### 7.4 Without sound, nothing is computed

In a song, a single track often plays only part of the time. Once the input has been silent for `memory()` seconds, silence is output without calling the product. When sound returns, computing starts from a cleared state (what was left is below −120 dB, so the difference cannot be heard). The product is not called during Bypass either.

People who write products do not have to do anything. A product that never stops sounding only has to answer "never ends" in `tail()`, and it will not rest.

What happens when is all in one table (`next()` in `src/runtime/rest.rs`). It is made like the table of keys in 7.7: the real code and this figure both look it up:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/rests-en-dark.svg">
  <img src="images/figures/rests-en-light.svg" width="760" alt="Down the side, running, passing the sound through and resting, once for normal use and once for Bypass. Across, four things: starting, stopping or jumping; the next grid beginning; no sound being left; sound or a note arriving. All 24 cells hold the next situation and what to do. Running always starts again from empty. Resting begins only when no sound is left. Sound arriving during Bypass does not start the processing. Below, with 33 samples of latency, switching Bypass off gives two dry cells. The fade back starts in the next cell">
</picture>

When leaving full Bypass, pass the dry signal through for enough whole cells to cover the latency. Even the last of these cells must schedule the next one. Otherwise the sound stays dry until a knob moves. With zero latency the fade back starts in the same cell as the switch.

Every order of "sound starts, sound stops, Bypass on, Bypass off, playback stops, a knob moves" happens to a product that may rest and to one that may not, at the same time, and the two have to sound the same (less than −120 dB apart). That includes the next thing happening before the last one has settled.

Even while there is sound, neither the parameters nor the song position do anything unusual in most grid cells, so checks that are not needed there are skipped. Whichever path is taken, not a single bit of the sound differs:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/paths-en-dark.svg">
  <img src="images/figures/paths-en-light.svg" width="760" alt="Sound from the DAW is cut into steps of 32 samples, and each step takes one of three paths. With a frame knob, a jump in the song, the memory or an open window, every check runs. When nothing happens, only the code of the product and a check for broken values run. When resting and silent, nothing is computed. The sound is bit for bit the same on every path">
</picture>

### 7.5 The same sound on every OS and CPU

The answers of additions and multiplications are fixed on every CPU. Those of math functions such as `sin`, `exp` and `pow` are not. Normally those of the OS are used, and the last digit of the answer differs by OS and CPU. In processing that feeds its output back (filters, distortion, reverbs), these differences add up.

A product that uses a swept filter and distortion with strong feedback was run for 2 seconds, and the difference measured:

| Math functions | Difference between x86-64 and ARM64 (both Linux) |
| --- | --- |
| Those of the OS | 23.8 % of the samples differ. The largest difference is −1.1 dBFS: it has become a different sound |
| Those of VOLUND | Not a single bit differs. Windows on x86-64 is the same as well |

VOLUND has these functions of its own.

- In a product you simply write `x.sin()`. The finished file contains the names the compiler calls, so those of the OS are not used. If a function is missing, linking stops. The math of the DAW and of other plugins does not change.
- For f32, the answer is the value closest to the mathematical one. There is only one such value, so using whichever instructions are fast on each CPU does not change the answer. The 21 functions that take one number were tested with every possible input (4.3 billion).
- For f64, the answer is the closest value or, rarely, the one next to it. Every CPU computes in the same order, so when it is the next one, it is the same next one everywhere.

The only differences left are the sign of 0 and the handling of tiny numbers around 10 to the power of −38, which do not reach the sound. When the version of Rust changes, formulas in the standard library may change, and with them the last digit.

### 7.6 Handing over between threads

The DAW thread, the audio thread and the window thread never wait for each other. Instead of locks, they use promises about the order of reads and writes (the `Ordering` of atomics). With one wrong promise, the code still works on x86, and loses something now and then only on ARM, such as Apple silicon.

What one mistake does, on the way from a turned knob to the sound:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/knob-en-dark.svg">
  <img src="images/figures/knob-en-light.svg" width="760" alt="The order of two threads on the way from a turned knob to the sound. In the old way, the audio thread clears the notice with a plain write. On ARM the clearing lands late, only the mark of a knob turned by the DAW in between is left behind, and the sound never hears it. In the new way, reading and clearing are one move, nothing slips in, and the next block hears it">
</picture>

The lines in the figure are drawn from an order found by really running the steps. Every handover is checked in three ways (`src/tests/order.rs`):

1. The steps are copied into a small model, and every order that can happen on x86 and ARM is tried.
2. Steps with one promise removed must break. If they do not, the model has missed something.
3. The real code is run once, and its reads, writes and promises are compared with the steps one by one.

| Handover | From, to | What must hold |
| --- | --- | --- |
| Turned knob (AU) | DAW → audio | A mark is never left behind. With the mark comes the new value |
| Change with a set time (AU) | DAW → audio | If the list is taken by another thread, the value goes the way of a turned knob. An older change that is still in the list does not come after it |
| Value moved in the window | window → audio | The same as for a turned knob |
| Loaded settings | DAW → audio | Never mixed with the old settings |
| Pressed button | window → audio | Not one press is lost. With it come the knobs moved before it |
| Requests | audio → main thread of the DAW | With the request comes its reason |
| Bell (AU) | audio → main thread of the DAW | A request that did not ring is still served |
| Ring for the meters | audio → window | Data still being written is always dropped |
| Room | both ways | Only one is inside, and sees what the last one left |
| Space for remembered sound | background thread ⇄ audio | Once it is known to be there, its content is visible |
| Heavy computing (`Job`) | audio ⇄ background thread | Only the side whose turn it is touches the question and the answer, and it sees all that the other side wrote |
| Numbers that are not knobs (`[[saved]]`) | audio ⇄ main thread | Kept in a room that one thread enters at a time. The audio thread does not wait: if somebody is inside, it comes back in the next block |
| Files the user chose (`[[file]]`) | reading thread → audio | The same kind of room, with the same notice that something new is in it |

### 7.7 How a note arrives

Each of the 16 channels remembers the pending bank separately from the active sound. Copy both to the note when it arrives. Even at the same sample, a later change cannot alter an earlier note.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/program-en-dark.svg">
  <img src="images/figures/program-en-light.svg" width="760" alt="From left to right, high byte 1 and low byte 2 prepare bank 130 while bank 0 still plays. Program Change 5 selects sound 5 in bank 130.">
</picture>

Library Player verifies each file and bank map during preparation. The project keeps the identity of the selected sound. On reopening, it finds that identity even in a different slot.

An SF2 voice can start inside its loop. The return point stays within the sample and the loop end is checked. After adding the preset adjustment to the instrument scale, limit the pitch step to 0–1200 cents per key.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/assets-en-dark.svg">
  <img src="images/figures/assets-en-light.svg" width="760" alt="Choose an SF2 and map or a WAV. Check SHA-256 and play the matching slot. A missing or changed file or map stays silent.">
</picture>

An instrument starts to sound on the exact sample of the note. VOLUND splits `process()` where a note arrives and calls `note()` in between, so the product never counts samples.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/notes-en-dark.svg">
  <img src="images/figures/notes-en-light.svg" width="760" alt="At the top, a key and the pedal from the DAW. Below, the order in which the product is called. process() is split at the head of every grid cell of 32 samples, and where a note arrives. note() is called on the exact sample the key is pressed, and it sounds from there. Letting go of the key while the pedal is down is not passed on. note() says it is released on the sample the pedal comes up">
</picture>

- CLAP, VST3 and AU each hand over notes in their own way. All three are turned into the same shape (`Note`) first, so the sound does not differ by a single bit between formats.
- VOLUND takes care of the pedal, of a key pressed again, and of the cleaning up when playback stops. For every key pressed, one release arrives, once.
- Pitch bend is smoothed for every sample, so it never moves in steps.
- A product that takes no notes only pays for asking whether it does (about 10 instructions in a block of 64 samples, or about 30 with a knob moving).

The figure above is one example, of ordinary playing. Miss a case, such as letting go of the pedal during Bypass, or stopping playback with a key down, and a note hangs forever. So everything that can happen to a key is in one table:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/keys-en-dark.svg">
  <img src="images/figures/keys-en-light.svg" width="760" alt="Eight events across, seven situations down. Each of the 56 cells holds the next situation and what the product is told. A key pressed during Bypass does not sound, but the pedal is still followed. Letting go of a key with the pedal down leaves the note held by the pedal, and the release is told when the pedal comes up. When playback stops, both keys and pedal are forgotten">
</picture>

This table is not a copy made for explaining (`next()` in `src/runtime/keys.rs`).

1. The real code looks it up for every key. The figure above is drawn from the same table, so the figure and the code cannot drift apart.
2. An empty cell does not compile. Add a situation or an event, and you cannot go on until every cell is decided.
3. Mistakes in the table itself are caught by rules, such as "with finger and pedal both up, it is always quiet" and "nothing is told during Bypass".
4. Every order of five events (32,768 of them) runs through the real code, and each step is checked against the table.

**When the product wants the pedals itself.** A real damper does not only go up and down: it can touch the strings a little. So a product can ask for the pedals (`audio.pedals = true`), and then VOLUND no longer holds back a release:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/pedals-en-dark.svg">
  <img src="images/figures/pedals-en-light.svg" width="760" alt="The same key and the same pedal, seen by two products. The key is pressed, the pedal goes half down and then all the way, the finger leaves the key, and at last the pedal comes up. An ordinary product hears two things: pressed, and released when the pedal comes up. A product with audio.pedals hears five, each at its own time: pressed, the pedal at 64, at 127, released when the finger leaves, and the pedal at 0">
</picture>

- The table above stays as it is. The keys are simply never told that the sustain pedal is down, so every release goes straight on (`src/runtime/feet.rs`).
- After every `reset()` the product believes that all pedals are up. So VOLUND keeps what the product has been told, and tells it again. Every order of four events (20,736 of them) runs through the real code: whenever it computes, the product knows how deep the pedals are.
- As long as a pedal holds notes, the product may sound without a key. So it does not rest.

**What a finger does to a single note.** On some keyboards a finger that is already down can bend its note, press harder or slide along the key, and a DAW can draw the same as a line for one note. Every format says this in its own way, and one of them says it through the channel: each finger plays on a channel of its own (MPE). So before anything moves, it has to be clear whom a message is for. That is one table, and what happens to a note is another:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/fingers-en-dark.svg">
  <img src="images/figures/fingers-en-light.svg" width="760" alt="Two tables. Above, whom a movement reaches: when the message names a note, only that note, whatever it is. Without a name, bending an ordinary channel or the channel of the whole hand reaches everything in the product, and bending the channel of one finger reaches the notes on that channel. Pressing and sliding reach the notes on the channel, or every note of the hand when they come on the channel of the hand. Below, what happens to one note in the situations not followed, held, and released but still ringing. Pressed: it begins where the finger is. The finger moves: it goes there in 5 ms, also while it rings. The same finger plays another note: a ringing note is left the way it is. Playback stops: it is forgotten">
</picture>

- The tables are `reach()` and `next()` in `src/runtime/touch.rs`. The same 4 points as above hold for them.
- The product sees one shape (`Touch`), the same in every format: the pitch in semitones, the pressure, and the slide. All three are 0 while nothing is done.
- The last column but one came from a bug that was found while this was made: a note that was still ringing followed the finger to its next note, and its pitch jumped. The table had no column for it.
- Only a product with `audio.mpe = true` has any of this. The others pay nothing for it.

**Sending notes.** A product can also send notes, to the next instrument: an arpeggiator, a chord maker. There the danger lies on the other side. A note that was sent and never released hangs in an instrument that VOLUND does not even see. So VOLUND keeps track of what the product has sent, one key at a time:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/sending-en-dark.svg">
  <img src="images/figures/sending-en-light.svg" width="760" alt="At the top, a clock with three keys that arrive and stay down. The product plays them one by one. When playback stops, the note that rings at that moment is released by VOLUND, because the product has forgotten it. While Bypass is on, a key goes straight through. Below, the table for one key of the notes sent, with the situations silent and ringing. The product presses it: it rings, and one that already rings is released first. The product releases it: it is silent, and nothing is said if it was silent already. Playback stops, the position jumps, Bypass goes on or off, or the product breaks: everything that rings is released">
</picture>

- The table is `next()` in `src/runtime/sending.rs`. The same 4 points as above hold for it.
- `reset()` of the product only has to forget. Whatever still rings then is released.
- The notes go out at exact samples and in order, the same in every format and at every block size.
- Only a product with `audio.midi_out = true` or the category `note-effect` has any of this. The others pay nothing for it.

### 7.8 A budget for weight

Weight is part of the design, not only behavior. Measuring time does not show when each new feature adds a little, because the same work can take twice as long on a busy machine. The number of instructions is the same every time. The counting uses the same build settings as a product, so adding something unrelated does not move it. The inside of system functions such as memcpy is not counted, because each processor gets a different version of them.

One block (64 samples in stereo) has an upper limit of instructions. They are counted with the smallest product, about one knob:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/weight-en-dark.svg">
  <img src="images/figures/weight-en-light.svg" width="760" alt="Bars for CLAP, VST3 and AU, showing the most instructions allowed with the knobs at rest, with a knob moving, and in silence. In every format silence is the lightest and a moving knob the heaviest">
</picture>

- The automatic checks step through one instruction at a time while a block is processed, and stop at 1 % over the limit (`src/tests/cost.rs`). They also stop at more than 3 % under it, so that the limit gets lowered.
- To raise a limit, the pull request has to say what the extra work is for. Nothing gets heavier unnoticed.
- Counting works on Linux with x86-64 only. Other systems and processors run the same code, so growth is similar, but the numbers differ.

### 7.9 A long sound as a filter

A room, the cabinet of an amplifier, an equalizer that leaves the shape of the sound alone: each is a long sound that every sample of the input sets off again (convolution). Five seconds of a room are 240,000 multiplications for every sample. In large portions the work is hundreds of times less, but a portion has to be complete before it can be computed, and that is heard as latency. So only what comes late in the long sound is done in large portions:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/pieces-en-dark.svg">
  <img src="images/figures/pieces-en-light.svg" width="760" alt="The long sound is divided into 5 parts. The first 32 samples are multiplied as they are. The rest has stretches of 32, 256, 2,048 and 8,192 samples, longer toward the end. Below, the part with 256 as an example: a stretch arrives, is computed in 8 equal shares during the next one, and is heard after that. This part begins at sample 512, so it is just in time">
</picture>

- **There is no latency**, at any length and any block size. Every part begins 2 stretches after the start, which is exactly the time it takes for a stretch to arrive and to be computed.
- **The work is spread out.** Every grid cell of 32 samples gets a share of about the same size. There is no moment at which a large portion is due, and no second thread whose lateness could be heard, so the sound is the same every time.
- **Nothing is computed twice.** Sound has no imaginary part, and the usual way throws away half of what it computes. Here every sample is turned by a growing angle first, up to a quarter of a circle. Then the first half of the answer comes back in the real part and the second half in the imaginary part (`src/dsp/spin.rs`).
- Four neighboring values are computed at once, with the instructions that every x86-64 and every ARM64 processor has. They round in the same way, so the sound does not differ.

**When the long sound changes**, because a knob moved, the new one is designed in the background (`Job`), and the sound goes over without a gap. Each part does so by itself, at the beginning of a stretch of its own. What is kept of the past is the input, which does not depend on the long sound, so what is ringing keeps ringing:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/over-en-dark.svg">
  <img src="images/figures/over-en-light.svg" width="760" alt="How the 5 parts go over when the long sound changes. Each goes over in a straight line from the old sound to the new one, at the beginning of a stretch of its own. The shorter the stretch, the sooner. The part with the longest, 8,192, is the last">
</picture>

| Now | A new sound is there | No new sound |
| --- | --- | --- |
| Old | Warm | Old |
| Warm: both are computed, the old one is heard | Fade | Old |
| Fade: from the old one to the new one | Fade, or New at the end | Old |
| New | New | Old: the new one is the old one from here on |

The figure is drawn from this table (`next()` in `src/dsp/convolution.rs`). A stretch is warm once because the second half of its answer is only heard in the next one. The change is over when every part has reached New, and only then the next one begins.

- An equalizer can be designed in two ways. `Impulse::even` delays every frequency by the same time, half of its length, and the product reports that latency. `Impulse::quick` has none, and delays the frequencies around a bend in the curve a little, as analog circuits do.

### 7.10 Starting in the middle of a song

A host that exports one passage, or prepares the sound of a track ahead of time, does not want to play the whole song first. How much has to come before the passage is something only the product knows, so it is asked ([#115](https://github.com/kajisho5/volund/issues/115); 8.4 in the specification).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/history-en-dark.svg">
  <img src="images/figures/history-en-light.svg" width="760" alt="Two ways to get the sound at one place in a song. One plays from the start of the song. The other starts a little before the place, from the state after reset(). What is before the place is thrown away. From the place on, both are the same to the last bit, if the start was history() samples before it or earlier.">
</picture>

| Question | Decision | Reason |
| --- | --- | --- |
| Why not use the tail or `memory()` | A number of its own, in samples | The tail says how long something can be heard after the input. `memory()` allows a difference below −120 dB. Neither says that the sound is the same |
| What if the product cannot say | "Unknown" is an answer, and it is the default | An ordinary filter fades away without ever ending. A guess would be believed |
| Who adds what the common frame needs | VOLUND | The product does not know how long a knob is joined, or that a change waits for the next cell |
| How is the promise kept honest | S23 starts at the promised place and compares every sample | One sample too few is found |

### 7.11 More than one output

A drummer wants the snare on a track of its own. So an instrument can have further outputs, and an effect further side-chains ([#46](https://github.com/kajisho5/volund/issues/46); 5.8 in the specification, where the figure is).

| Question | Decision | Reason |
| --- | --- | --- |
| What if the host has an output switched off | `add_to()` puts its sound on the main one | Most hosts open only the main output at first. A drum that nobody hears looks like a bug of the product |
| Where are the outputs written down | In `volund.toml`, in order, and the order is kept by `volund.lock` | VST3 and AU know an output only by its place in the list. If two change places, a saved song sends the snare to the track of the hat |
| Why only instruments | An effect has one output | Mix, Bypass and Delta need an output that matches the input. With several, nobody can say what Bypass is |
| What does the common frame do with them | Output and Bypass act on all alike, and so does the check for broken values | Turning the product down must not change the balance of the drums |
| What does a product without them pay | About 20 instructions for each block in CLAP and VST3, and about 50 in an AU. Nothing for each sample | Each block asks a few times whether there are any. Measured with a block of 64 samples; the budget in 7.8 went up by that much |
| How does an AU know which outputs are used | One that the host took in the block before is used | The host does not say it. The price is one block: a newly opened output still sounds on the main one, and one that was closed is silent. That a host set the format of an output does not count, because one that sets them all and takes only the main one would lose the first hit |
| How is it checked | S24 switches each of them on and off, and plays every key alone | A sound that is lost on a closed output is found with its key |

## 8. Formats and numbers

| Format | How it is made | OS |
| --- | --- | --- |
| CLAP | directly | Windows, macOS, Linux |
| VST3 | directly | Windows, macOS, Linux |
| AU (v2) | directly | macOS |
| AAX | clap-wrapper plus VOLUND's additions | Windows, macOS |

The functions AU borrows from macOS (CoreFoundation, AudioToolbox, libdispatch) are looked up when a DAW opens the plugin as AU. When it is opened as CLAP or VST3, they are not touched. Stand-ins can be passed instead, so the AU interface can be tested on any OS.

CLAP, clap-wrapper and the VST3 SDK are all under the MIT license (confirmed: the LICENSE of the VST3 SDK that v0.16.0 fetches). They can be used together with Apache 2.0.

**Managing the numbers**

- The product ids of each format and the parameter numbers are recorded in `volund.lock`, which is committed.
- Parameters are numbered from 1 "in the order in which they first appear". Shared ones such as Bypass and Mix stand in the same row. A removed number is never used again.
- The reason: in AU, the order by number affects automation in Logic and GarageBand (stated in clap-wrapper's headers; not confirmed on a real machine). If a new number always comes last, the order does not move. The AU interface always lists the parameters in the order of their numbers.
- Changing a range, a curve or the number of steps changes the meaning of saved automation. `volund check` stops it.
- The same goes for the count of a `[[saved]]` row. Its numbers are found by the `id`, and with another count they would silently become the default.

**What goes into a preset**

- All knobs do. Of `[[saved]]`, only the product can tell: the recording an instrument plays is part of the sound, but the noise learned from one track is not, and a sound chosen later must not throw it away. So each row says it with `preset`, and without a word it stays out.
- The numbers of a chosen sound wait in the same room as those of an opened project (the figure in 6.6 of the specification), but only its own rows are taken from there. An opened project replaces everything at once. A chosen sound does not: its knobs glide, so that it does not click, and what the product is learning in the other rows goes on.

## 9. AAX

### 9.1 What clap-wrapper can and cannot do today

This was found by reading the code of v0.16.0. It has not been built or run yet, because there is no SDK here.

| Item | Today | What VOLUND does |
| --- | --- | --- |
| Audio input and output, MIDI, tempo | present | uses it as it is |
| Parameter automation, start and end of touching a knob | present | uses it as it is |
| Saving and loading, reporting latency, window | present | uses it as it is |
| Product ids | computed from a string unless given | passes the fixed ids in `volund.lock` |
| Side-chain | missing (receives the notice that something was connected and does nothing) | **adds it** |
| Bypass | does not look at CLAP's flag | **adds it** |
| Asking for a restart while running | an empty function | **adds it** (needed for settings that change the latency) |
| Notice of an offline export | receives it and does nothing | **adds it** (so that exports come out the same) |
| Track name | always answers "none" | not in the first scope (no feature uses it yet) |
| Page tables for control surfaces | missing | **adds them** (made from `[[page]]` in `volund.toml`) |
| Gain reduction meter | missing | **adds it** (passed from `[[readout]]`) |
| AudioSuite (processing files directly) | missing | not in the first scope. To be decided after stage 7 |

What is added is also proposed to the clap-wrapper project. Until it is accepted, it is kept as a patch against a fixed version.

### 9.2 Handling of the SDK

- When its automatic download of dependencies is on, clap-wrapper also fetches the AAX SDK from a public repository (confirmed). It is not confirmed under which terms that SDK would then be used.
- VOLUND always turns this download off. AAX is built only when `VOLUND_AAX_SDK` gives a location. Otherwise it is skipped, and you are told why.
- The SDK does not go into the repository. Both `.gitignore` and check C06 prevent it.

### 9.3 What is needed before signing (confirmed on the pages of Avid and PACE, 2026-12-22)

| What | For | Cost |
| --- | --- | --- |
| Registration as an Avid developer, and the SDK | building | free |
| The developer version of Pro Tools and its license on iLok | trying plugins before they are signed | you apply for the license |
| PACE's signing tools, and an iLok USB (2nd generation or later) | running in the regular Pro Tools | the tools are free; the USB is bought |
| PACE's cloud signing | signing within automatic builds | paid; the price is not confirmed |

No review or certification by Avid is needed.

### 9.4 Steps

1. First make the checks that work without the SDK (numbers, categories, channel layouts, page tables, short names).
2. Build with the SDK and fill in the checklist in the developer version of Pro Tools.
3. Sign, and go through the same checklist in the regular Pro Tools.

## 10. The sheath: swapping and isolation

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/sheath-en-dark.svg">
  <img src="images/figures/sheath-en-light.svg" width="760" alt="Only the sheath (the outer CLAP) and the window live in the process of the DAW. The inner plugin runs in a child process and exchanges sound with the sheath through shared memory. When a new inner plugin is ready, it takes the place of the old one. This is a design and does not run yet">
</picture>

The DAW only sees the sheath. Both the sheath and the inner plugin are CLAP, so the DAW does not notice when the inside is replaced.

**Swapping**: when a file changes, it is rebuilt, the current settings are copied, and the sound moves over to the new one in 20 ms. If the build fails, the old inner plugin keeps playing and the window shows the error. Changes to the window alone are reloaded without a build.
The same mechanism is used for parameters that change the latency (`restart = true`). Even if the host does not respond when asked to restart, it is enough to make a new instance inside and move over.

**Isolation**: the inner plugin runs in a child process. If it crashes, it is started again and put back to its last settings, while the dry signal with the latency compensated plays.
The window stays on the DAW's side, because the risk is in the product's DSP, not in VOLUND's window. This way the same design works on macOS too, where embedding a window from another process is hard.

**The round trip was measured** (an experiment with only shared memory and waiting; 10,000 times every 1.33 ms, on a virtual machine with 4 cores, Linux):

| How it waits | Median | 99 % | 99.9 % | Maximum |
| --- | --- | --- | --- | --- |
| Sleeps | 120 µs | 264 µs | 528 µs | 2,440 µs |
| Spins for 60 µs, then sleeps | 77 µs | 252 µs | 702 µs | 1,313 µs |
| The same, with real-time priority | 66 µs | 220 µs | 383 µs | 1,936 µs |

For 64 samples (1.33 ms at 48 kHz), that takes 5 to 9 % at the median, and once in a while it is too late. The values on a real PC are not confirmed. So there are two ways.

| Way | Latency | Use |
| --- | --- | --- |
| Waiting on the spot | does not grow | during development (the default of `volund live`) |
| Running one block late | grows by one block, which is reported to the DAW | when you want isolation in what you distribute |

By default, what you distribute has no isolation, and no sheath either. `seal` and `ship` do not accept anything made with `live`.
If a DAW forbids starting child processes, it runs in the same process, and the window says so.

## 11. The window

When a long list stops moving, only whole columns appear. Pressing the margin cannot select a hidden item. Pointing at the margin or pressing it slides the list on by one column, so every column can be reached with a finger or a pen alone.

- A window is made automatically from the parameters. Nothing has to be written.
- To put it together by hand, `[[place]]` in `volund.toml` says where each part goes and how large it is. It can start from the automatic one.
- What is not there can be drawn in Rust, in the product: a function that returns a part. It can move several parameters at once and hear the sound. If it breaks, only that part stops.
- It does not connect to the outside. Window parts and fonts are inside the plugin.
- Everything can be used with the keyboard alone. Unless text is being typed or a screen reader is at work in the window, keys are handed back to the DAW (so the space bar for playback is not taken away). How far this works has to be tested in each DAW (not confirmed).

### 11.1 The light window

What turned out to be heavy was not the sound but the window. Results measured with the original code base (Linux, virtual display):

| What was measured | Memory |
| --- | --- |
| One instance of the DSP (9 of 10 products) | 0.13 to 0.29 MB |
| One window (WebView) | about 430 MB |

So VOLUND draws the window itself, and the WebView is only for windows that cannot be made any other way:

| Way of drawing | Chosen when | Memory |
| --- | --- | --- |
| Light window: drawn directly by VOLUND | always, unless you ask for the other one | expected to be about 10 MB (calculated only, not measured) |
| Free window: the OS's WebView | you want a page in HTML and JavaScript (`ui.engine = "web"`, not made yet) | reduced by sharing the browser between open windows |

- Both return their memory when the window closes.
- On Windows, the browser is shared with the [method Microsoft describes](https://learn.microsoft.com/microsoft-edge/webview2/concepts/performance). How much can be shared on macOS is not confirmed.
- In the light window, VOLUND also takes care of the keyboard and of screen readers. Only for fields where Japanese is typed, the OS's input field is used.

Putting a window together by hand, and what goes back and forth between a part of your own and the DAW:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/place-en-dark.svg">
  <img src="images/figures/place-en-light.svg" width="760" alt="Each [[place]] in volund.toml puts a knob or a part of your own in the window. The part moves its parameters with values() and hears where they are with set()">
</picture>

For meters and graphs, the audio thread hands over the sound and the values. The window does the computing, so the audio thread only has to write:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/meters-en-dark.svg">
  <img src="images/figures/meters-en-light.svg" width="760" alt="The audio thread writes the sound going in, the sound coming out and the values of the product (b.show(), cx.show()) into a ring, only while a window is watching. The window thread reads what is new 60 times a second, computes peaks, spectrum and loudness, and repaints only what changed. If it reads late, old data is dropped">
</picture>

A meter that compares before and after your plugin (`kind = "change"`) reads both the sound going in and the sound coming out. With look-ahead, the output is late. Compared as they are, the two would look different even when nothing was changed, so the window makes the input wait just as long:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/change-en-dark.svg">
  <img src="images/figures/change-en-light.svg" width="760" alt="The sound from the DAW splits in two. The thick line goes through your plugin and comes out late, by look-ahead and the like. The thin line skips the plugin and waits on the window's side for as many samples as latency() says. Once both are at the same moment, before and after are compared">
</picture>

Buttons in the window go the other way. The window only counts the presses, and the audio thread picks them up at the start of the next grid cell. What happens then comes back to the window the same way as the meters:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/button-en-dark.svg">
  <img src="images/figures/button-en-light.svg" width="760" alt="Pressing a button in the window and letting go adds 1 to a count. The audio thread picks it up at the start of the next grid cell of 32 samples, and cx.pressed() in control() is true once. While the product listens, its progress goes back to the window through cx.show() and becomes a line running around the frame of the button">
</picture>

Touching the window with a finger or a mouse is in one table too, like the keys in 7.7 (`next()` in `src/view/hand.rs`). The worst case is a window that disappears while a knob is held: unless the DAW is told that it was let go, it goes on believing that the knob is being moved:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/touch-en-dark.svg">
  <img src="images/figures/touch-en-light.svg" width="760" alt="Down the side, ten things: pressing a knob, pressing it twice, pressing a choice, a meter or a button, an empty place, moving, letting go, the window hiding or closing, the wheel and a key. Across, four situations: nothing is pressed, a knob is held, something that decides on release is pressed, a meter or a button is pressed. All 40 cells hold the next situation and what to do. If the window disappears while a knob is held, the DAW is always told that it was let go. If the next press comes without a release, the first one is let go of first. While something is pressed, the wheel and keys do nothing">
</picture>

Every order of 15 ways of touching (four at a time, 50,625 orders) goes through the real screen, and "grabbed" and "let go" have to come in pairs every time.

Pressing a button is the same (`next()` in `src/view/button.rs`). It decides only on release, on Enter or when held to the end, and then it is always at rest again, so one press never decides twice:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/press-en-dark.svg">
  <img src="images/figures/press-en-light.svg" width="760" alt="Down the side, seven things: pressed with a finger, Enter pressed, kept pressed, released, leaving or the window hiding, 0.9 seconds passing, and the product finishing its work. Across, the two situations of a button that decides on release and the four of a button that decides when held. All 42 cells hold the next situation and whether it decides. A press is not lost if the product finishes at that very moment">
</picture>

The keys of the keyboard are in one table too (`next()` in `src/window/focus.rs`). In a DAW, the space bar and the rest belong to the DAW, so the window takes them only while something is typed, or while a screen reader that brought them there is at work. In a program of its own, whatever the frame gets belongs to the window in it:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/focus-en-dark.svg">
  <img src="images/figures/focus-en-light.svg" width="760" alt="Where the keys of the keyboard go. Across, two situations in a DAW and four as a program of its own. Down the side, seven things that happen. In a DAW, the window takes the keys only while something is typed or a screen reader has brought them, and returns them. As a program, it takes all that the frame gets. If the frame had them first, it takes them once it is shown. If the system brought the keys for a screen reader that does not need them, it returns them too. When the window is closed, it stops the typing and returns the keys">
</picture>

There are only so many situations a window and a system can be in together, so a test visits all of them, however long the way, and shows the shortest way to one that is wrong. The keys must never end up in a frame that has no use for them, nor in a window that nobody sees.

When the mouse has rested on a part for 0.7 seconds, the `help` of the part comes up along the edge of the window. It never covers the part itself, and it is gone as soon as the part is used (`next()` in `src/view/note.rs`):

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/help-en-dark.svg">
  <img src="images/figures/help-en-light.svg" width="760" alt="Down the side, four things: the mouse moves on the part, rests for 0.7 seconds, the part is pressed, turned with the wheel or moved with a key, and the mouse leaves or goes to another part. Across, four situations: nothing, waiting, shown, and after use. All 16 cells hold the next situation. After use it stays away until the mouse has left the part">
</picture>

### 11.2 The look

Out of 3 proposals shown as images, the one drawn with lines only was chosen. It has a white and a black background.

**Every part is the same single line.** Straight, it is a slider or a scale; bent, it is the ring of a knob. The thin line is the range, the thick line is the value.

| Rule | Value (pixels at 100 %) |
| --- | --- |
| Thick and thin lines | 6.5 and 1.2 (half as dark). On black, thick lines are 5 % thinner, because a bright line of the same width looks thicker |
| Knob | Radius 46, 270 degrees clockwise from the lower left. With negative and positive values, it grows from 0 |
| Layout | Parts are 98 wide, 28 apart, with a margin of 28. Continuous values on top, choices below, Bypass at the right of the product name |
| Choices | A switch if the steps are just Off and On. If the names fit side by side, all of them are shown, with a thick line under the chosen one. If not, only the current one is shown, and it opens. The line swells the moment you press, holds for 0.085 seconds, then moves to the next name. The value changes at once |
| Pages | When the parameters do not fit on one sheet (automatic: up to a height of 660), or when there are two or more `[[page]]`. The names stand along the top with a thick line under the current one. Press one, and the parts slide sideways to the next page |
| Buttons | `look` chooses one of 13 (spec 11.1). Each is a formula of where you pressed, the seconds since you pressed, the seconds since you let go, and the progress. No in-between shapes or pictures are stored. They move from where you press, so the same button moves differently depending on where you touch it. Within 1.4 seconds of letting go, each one is back to its first picture and stops |
| Looks to choose from | Besides the standard ones above: 8 for knobs, 2 for turning through steps, 5 for switches, and 12 for the line under names side by side (spec 11.1). All of them are drawn with lines only. With `waveform`, sound is run through the product, and the wave that comes out becomes the line. Only the ones you use go into the product |
| Colours | White `#ffffff` with ink `#111317`, black `#16181b` with ink `#eceef1`. The only other colours are `#ed3b17` and `#ff522e`, for what a person may have to act on (such as Bypass being on) |
| Typeface | Geist (OFL 1.1): the letters of Europe, digits and signs. Values 27, names 14, units 12. The shapes take 75 KB. Japanese and others come from the typefaces of the computer (spec 11.6) |
| Pictures of sound | 23 graphs, 26 solids, 13 of water, fire and light (spec 11.1). The darkness of every pixel is computed each time, in shades of ink only. No GPU is needed. Water and grains move by computing each frame from the one before |
| Not used | Images. Shadows, gradients, cards with round corners (shades in pictures of sound come only from the measured sound or the shape) |

**The window is kept as formulas and numbers, not as a picture.** No picture of the whole window is held in memory. When a value changes, only the 16×16 pixel tiles that change are computed from the formulas and handed to the OS. A test makes sure that a picture painted piece by piece is the same, to the pixel, as one painted from scratch.

**Curves to drag** (spec 11.2). One point moves two parameters, and the line says what the sound does:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/curves-en-dark.svg">
  <img src="images/figures/curves-en-light.svg" width="760" alt="A finger pulls a point of the curve. The part turns its place into two parameters, the frequency and the amount, and both go to the DAW as if two knobs had been turned. The filters in the sound take the two values, and so does a second set of the same filters in the window, which draws the line">
</picture>

| Question | Answer | Reason |
| --- | --- | --- |
| How does a drag reach the DAW | As the parameters themselves, each grabbed when it first moves | A knob that did not move must not be written over in the automation |
| Where does the line come from | From `volund::dsp::Filter` and `Compressor`, with the values of the knobs | A second formula for the picture would drift away from the sound. A test plays sines through the filters and compares them with the pixels |
| What if the finger leaves the range | The goal goes on with the finger, and the knob stays at its end | Coming back, the point is under the finger again |

**A keyboard, and A and B** (spec 11.2). A key played in the window goes to the sound without a lock, and what is held comes back:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/played-en-dark.svg">
  <img src="images/figures/played-en-light.svg" width="760" alt="A finger on the keyboard in the window. Each time a key goes down or up, the window adds one to the count of that key. At the start of the next block the sound reads the counts: an odd count is a key that is down. The note joins those from the DAW, and the instrument plays both. The keys that are held go back to the window, which lights them">
</picture>

| Question | Answer | Reason |
| --- | --- | --- |
| How does a key reach the sound | As a count for each key, how often it went down or up. Only the window writes it, and an odd count is a key that is down | A queue can be full when the host stops asking for sound. A count cannot, and the key never stays down |
| What if a key is pressed and released between two blocks | It goes down in this block and up in the next one | It is heard. Of more presses than that, only the last one is |
| What does the DAW get | Nothing of the keyboard | The keyboard is for trying a sound. Sending notes out is a promise of its own (`audio.midi_out`), and a click in a window should not write into a song |
| Where do A and B live | In the plugin, not in the window and not in the project | Closing the window must not lose the other one. A project that holds a sound nobody hears would surprise whoever opens it |
| How do the parameters change | All are grabbed, all move, all are let go | A host that joins what overlaps has one step to undo |

**A file the user chooses** (spec 6.6). The project holds what tells whether it is still the same file:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/files-en-dark.svg">
  <img src="images/figures/files-en-light.svg" width="760" alt="What a project holds of a file is its place, its length and its SHA-256. A thread behind the sound reads the file and compares. The same contents: the waveform is shown and it plays. Other contents: silent until the user says that it is meant. Not there: silent until the user shows where it is. A note that already sounds keeps the recording it began with">
</picture>

| Question | Answer | Reason |
| --- | --- | --- |
| Who reads the file | A thread of its own, for each choice. The last choice counts, whichever is read first. Until then the one before goes on, but never one from another project | A file on a slow disk must not hold up the sound or the window |
| When does the sound start after a project is opened | After everything has been read | A bounce has the recording from its first sample |
| Who frees a recording that is no longer used | The main thread. It keeps a list of all that were handed over | The last note to let go would otherwise free memory on the audio thread |
| How is it chosen | With the window of the system, or by dropping it. On Linux through the desktop portal, which needs no library. Where there is none, by dropping | Each system already has one that people know |
| Is the replay memory used | Not in a product with a `[[file]]` | It knows nothing of a file. The old recording would still be heard after choosing another |

Before a sound goes to someone else, both want to know which files it needs (spec 16.5):

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/needed-en-dark.svg">
  <img src="images/figures/needed-en-light.svg" width="760" alt="Each file that a saved sound names is looked for, without its product. It is where it was, with the same contents: the same. The same contents are in the folder of --in: moved, and it has to be chosen again. Something else has its place: changed. It is nowhere: missing. The list tells the name, the length and the SHA-256, and never the folders">
</picture>

| Question | Answer | Reason |
| --- | --- | --- |
| Who can ask | Anyone who has what was saved (`volund assets`), and a host through CLAP. Not through VST3 and AU | There is no common way in those two, and the command reads what they saved as well |
| What is not in the list | The folders. A message does not show them either | They often hold the name of a person |
| Does it copy or fetch the files | No. It only says what is missing | VOLUND cannot know who may pass a recording on |

### 11.3 In a window of another program

A program with a window of its own can show the same parts (`volund::surface`, spec chapter 26), and a page in a browser can, too:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/surface-en-dark.svg">
  <img src="images/figures/surface-en-light.svg" width="760" alt="Your program has the window, the clock and the events. When something happens, it tells the surface. It asks whether the part still moves: if so, once more for the next picture, and if not, there is nothing to do until something happens. Only what changed is painted. A window of yours and a canvas in a browser show the same picture">
</picture>

| Question | Answer | Reason |
| --- | --- | --- |
| Whose are the window, the clock and the events | The program's. `Surface` has one part and its picture, and never calls back | Every toolkit and every browser has its own. Nothing has to be agreed on but numbers |
| What is promised | `volund::surface` and `volund::draw`. The rest of `src/view/` stays inside | The window of a product is free to change. What a program needs is what a part of your own in a product already uses |
| What is built | Only the parts and how they are drawn, with `default-features = false`. The sound, the formats and the windows are left out | In a program, the math functions of VOLUND (D16) would otherwise take the place of those of the system: a test found other numbers in code that has nothing to do with VOLUND. In a browser, chapter 7 cannot be promised: a browser has other rules for very small numbers, and a panic ends the page. So the sound is left out instead of its tests being relaxed. The sound in a browser is [#58](https://github.com/kajisho5/volund/issues/58) |
| Where the letters come from in a browser | VOLUND has those of Europe. The program gives the file of a typeface for the others (`add_typeface()`) | A page cannot read the typefaces of the computer, and VOLUND does not bring a typeface of several megabytes that nobody asked for |
| How is it kept the same | A test builds the example outside of the repository, as a program and for a browser, and compares 8 pictures | Not one value of a pixel differs |

## 12. Checks

| Group | Number | Examples |
| --- | --- | --- |
| C Settings and numbers | 7 | compatibility of the numbers, clashes between products of the same maker, missing AAX items, help texts |
| S Sound | 22 | block size, measured latency, notes that hang, abnormal input, the recording switch, replayed sound, differences from the sound of previous versions |
| P Parameters and saving | 6 | random settings, saved data cut short, loading old saved data |
| R Real-time safety | 5 | 0 memory allocations on the audio thread, 0 data races |
| U Window | 6 | opens without errors, 0 connections to the outside, keyboard use, the look of the two ways of drawing |
| F Formats | 5 | clap-validator, Steinberg's validator, auval, AAX, the Pro Tools checklist |

- Besides passed and failed there is always "skipped (reason)". A check skipped for lack of a tool does not count as passed.
- The results are written to `report.html` (for people) and `report.json` (for machines).
- To relax a limit, you write the reason in `volund.toml`. The report shows it too.
- **The sound of songs from previous versions is protected.** At every release, songs and fingerprints of their sound are kept. If a change alters the sound of earlier songs it stops, and if you meant it, a person approves. Because the sound is bit-identical on every OS (chapter 7), one record works everywhere.
- **The checks themselves are checked.** Each has an example that is broken on purpose. If it is not found, that is a failure of VOLUND.

With the 3 checks of chapter 14 (S22, F06, F07) there will be 55. They are added when they are made.

Many of these found real bugs in the products VOLUND grew out of (confirmed). Examples: endless loops on abnormal values, reverb that remains after a stop, results that change with every export, races that appear only on macOS on ARM.

To find out whether a product sounds the same on another computer, a render is kept with everything that decides it: the state, the sound that goes in, and the moves and notes with their samples (`volund repeat`, 16.3 of the specification).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/repeat-en-dark.svg">
  <img src="images/figures/repeat-en-light.svg" width="760" alt="How a kept sound is played again. The folder holds the saved state, the sound that goes in, and the moves and notes. All three go into a product that was just made in a new process. What comes out is compared with the sound in the folder. Then the same product plays something else with other settings, loads the state again and plays the same once more, and that is compared with the first time.">
</picture>

- Each time, the product runs in a new process, so nothing can be left over from before. The second pass is there because a DAW loads states into a product that has already played.
- "The same", "different", "not compared" and "cannot play" are four answers. Without a sound to compare with, and with silence, it says so and never "the same".
- It is only about one product. How plugins are connected, and the history of a song, belong to the DAW.

To find out whether a product is the same on every system, each of them tests it and writes a report, and `volund gather` puts them side by side (16.4 of the specification).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/gather-en-dark.svg">
  <img src="images/figures/gather-en-light.svg" width="760" alt="How the results of several systems are put side by side. Each system writes its own report. If a check failed somewhere, the product failed. Otherwise it is asked whether everything is there and about the same thing: the source of the sound, the songs, the systems and the formats. If not, or if the songs were skipped, the product stays undecided. Otherwise it is bit-identical if the songs were so on every system, and within the limit if they were not.">
</picture>

- The result of a table like this is believed without reading it. So "the same" is said only when everything is there: every system, every format, the same source and the same songs. In all other cases it says what is missing.
- It does not play anything. Each system has compared itself with the songs on record, and those are one file for all.

### 12.1 When a bug is found

A bug in something that moves between states is a cell that the design did not have, or decided wrongly. So the design is corrected first, and the code after it.

1. Find the cell. Which situation, and which thing that happened in it, was not in the table?
2. Add the situation or the event to the table. It does not build until all of its cells are decided, so its neighbours are thought through as well.
3. Write a test that shows the bug, and see it fail.
4. Correct the code. The figure is drawn from the same table, so it changes along with it.
5. Break the cell on purpose, and see that the test finds it.

The table for the keys (11.1) came about like this:

| What went wrong | The cell that was missing |
| --- | --- |
| On Windows, a program of its own did not listen to the keys until it was clicked | The frame has the keys before the window is in it |
| In a DAW, a window that was moved while a number was typed never took the keys again | The window is hidden, moved or closed while it has them |
| Found by the test, before anyone met it: a frame that had the keys was forgotten when the window in it closed | The window goes away while the frame has them |
| Found by the test, before anyone met it: a click on the title of the program made the window believe that it had lost the keys | News of a loss that arrives after the keys have come back. It is not a cell: the system is now asked where they are |

The same happened to the changes of knobs in AU. Every order of what can happen to one knob is run through the real code (`order_last_value_of_a_turned_knob_stays`):

| What went wrong | The cell that was missing |
| --- | --- |
| An older value of a knob won over a newer one | The newer one arrives while another thread is in the room of the list, and the older one waits in it |
| Found by the test: the same, one block later | The audio thread cannot get in, so the list is left over for the next block, whose own changes are newer |

What cannot be put in a table, such as a device that behaves differently from what its maker wrote, gets a test that imitates it.

## 13. Built with AI in mind

### 13.1 Why this is a pillar

| What you gain | Why |
| --- | --- |
| People have less to fix | The AI checks the sound as numbers and the window as images, and fixes things before handing over |
| Quality holds even if an AI does the work | Whoever makes it, the same 52 checks stop it. Relaxed limits leave a record |
| More people can make plugins (estimate) | They can describe the sound they want in words and decide by looking at what was measured |
| No dependence on a particular AI | The way in is ordinary commands and JSON. The connection also follows a widely used common standard (MCP) |

`listen`, `look`, `explain` and `--json` help people and automatic builds just as much. Only three things exist just for AI: the connection, the guide and the task collection.

An example of why eyes are needed: in the products VOLUND grew out of there was a test that "every window opens without errors", and still the logo in some windows was just a colored bar (confirmed). It was a mistake anyone would have noticed in an image.

There are 3 ways in which AI is involved, listed from the most important.

### 13.2 An AI makes the plugin (from stage 1)

When you have an AI make a plugin, it tends to stumble in the same places. For each of them, the tool does something about it.

| Where an AI stumbles | What VOLUND does |
| --- | --- |
| It cannot hear the sound | `volund listen` returns level, distortion, harmonics, aliasing, frequency response and latency as numbers and pictures, and also the difference from before the change |
| It cannot see the window | `volund look` turns the window into an image with any settings and size. It also returns lists of the parts and of every text it drew, in numbers: where it is, and whether it was cut off or shown as □ |
| It writes functions that do not exist | The guide for AI agents is one file (up to 300 lines). Its code is built and tested every time |
| It gets the settings wrong | The rules of `volund.toml` are published as a JSON Schema. `volund check` answers in seconds |
| It does not know the cause and fixes by guessing | With `--json`, every result has the code, the place, the value found, the passing value, the cause and the fix |
| It misses the important line in long output | The terminal gets up to 60 lines. The rest goes to a file |
| It relaxes the limits of checks to get through | Relaxed items and their reasons come first in the report. `ship` stops as long as they are there |
| It reorders the numbers and breaks compatibility | `volund.lock` and `volund check` stop it |
| It does not know the rules of the product | `volund new` creates an `AGENTS.md` along with it |

Only people can do the next 3 things. This is not a request to the AI; the code stops it.

- Publishing (`ship --publish`)
- Changes that break the compatibility of the numbers
- Shipping with relaxed limits

`volund mcp` is the way to use the same features from an AI app. It offers only 5 tools: `check`, `forge`, `temper`, `listen` and `look`.

### 13.3 The user's AI uses the plugin (stage 6)

- For each parameter, one sentence says "what it changes and when to use it". The window, the manual, screen readers and AI all use that sentence.
- Only when the user turns on a switch in the window does the plugin connect to an AI app on the same computer. It is off by default.
- An AI can only suggest. Ask it for "warmer", and it suggests values; the user compares them with the original by ear and keeps or discards them.
- Only settings and measured numbers are passed on, not the sound itself. The plugin does not connect to the outside.
- The user chooses which AI to use. There is no API key in the plugin.

### 13.4 Making sound with trained models (after stage 7)

So that it can be added as an optional part, passing large data and computing in the background with the latency reported are prepared first. The part that runs a model is not in the first scope.

## 14. Safety you can check

### 14.1 Why this is a pillar

An ordinary plugin runs with the same permissions as the DAW. If its maker has bad intentions, it can delete files and connect to the outside.

VOLUND does not say "safe because it was made with VOLUND". Someone with bad intentions can rewrite VOLUND itself, so a mark put on by the maker proves nothing. The people who use a plugin must be able to check on their own computer.

| Worry | How to check |
| --- | --- |
| The published code and the distributed file differ | Build again from the same code and compare (14.2) |
| It connects to the outside or changes files behind your back | Read from the file which OS features it can use (14.3) |
| Loud, inaudible sound comes out without anyone knowing | Measure and report it. Remove only the dangerous part (14.4) |
| It was changed on the way, or the maker is unknown | Signing and notarization (chapter 15) |

Some things still cannot be known. Tests may not find a trap that only springs on a certain day.

### 14.2 The same code gives the same file

- With the same code, VOLUND and compiler, the file is bit-identical whenever and wherever it is made.
- Check F07 builds again in another place without using anything cached, and compares every time.
- `forge` leaves a "record of how it was made": the fingerprint of the code (SHA-256), the versions of VOLUND and the compiler, the build options, and the SHA-256 of the resulting files. `ship` puts it into the distribution.
- Signing changes a file, so the SHA-256 before signing is written down too.
- If the code of a product is not public, its users cannot build it again. In that case 14.3, 14.4 and the signature have to do.
- If you build automatically in a public repository, GitHub can issue an [attestation](https://docs.github.com/actions/security-for-github-actions/using-artifact-attestations/using-artifact-attestations-to-establish-provenance-for-builds) of "which code this was made from". It is available on the free plan (confirmed).

On one Linux PC, the 5 builds for Windows, macOS and Linux were each made twice in different folders, and not a single byte differed (confirmed, 2026-12-24). Builds made on a Windows or macOS PC are not confirmed.

The other way round does not hold: builds for two systems are two files, although they sound the same. So there is a second number, for what decides the sound (`tool/engine.rs`), and it lies in a record next to each file:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/engine-en-dark.svg">
  <img src="images/figures/engine-en-light.svg" width="760" alt="What goes into the number of the sound, and what does not. The source of the product and the files it reads, the settings that reach the sound, the other libraries, and the sound part of VOLUND run together into one number, engine. Names, help texts, the version, the look of the window, and the system and CPU stay outside. A build for Windows and one for macOS are two different files with the same engine.">
</picture>

- It is made of contents and not of results, so it costs nothing and needs no agreement about what to play. In return it can only say "made from the same source", never "sounds the same".
- When in doubt, something counts. Then the number differs once too often, and the host asks again. The other mistake, the same number for two sounds, would be silent.
- All settings are listed by name in the code, those that count and those that do not. A new setting does not compile until someone has decided.

### 14.3 Looking inside: volund assay

It works on plugins by other makers too.

| What it shows | Contents |
| --- | --- |
| Identity | Name, maker, version, supported OSes |
| Signature and notarization | Present, missing or broken |
| What it is able to do | Connect to the outside, run another program, open, write or delete files, load code later, read the screen or input, read today's date |
| Declaration | The reasons the maker gave. Anything not declared stands out |
| Record of how it was made | If there is one, the command to build it again and compare |
| What could not be examined | Always shown |

- **It examines a plugin without running it**, because a trap would spring as soon as it was loaded. It reads the list of "features borrowed from the OS" inside the file.
- "Is able to" and "does" are kept apart. On Linux, just opening a window uses the same features as a network connection (confirmed). It never says "connects to the outside" from the list alone.
- A plugin that can load code later can also use features that are not in the list. In that case it says "there may be more".
- Only with `--run` does it play the plugin in a separate process and measure the sound that comes out (14.4). It first warns that a trap would run, and starts after confirmation. Playing it with restricted permissions comes after the sheath (chapter 10).

The maker writes the features used and the reasons in `volund.toml`. What VOLUND itself uses is added automatically. If a feature that was not declared is found, check F06 fails it.

A volume plugin without a window, made with the current foundation (Linux), borrows 87 functions from the outside. Those for networking, other programs, files and loading later were 0, and they were also 0 when it was run and recorded (confirmed). Since then, saving a sound (`docs/spec.md`, chapter 10) borrows the ones for files too: a plugin reads and writes only in the folder of its own presets.

### 14.4 Sound you cannot hear

Inaudible sound is not bad in itself. Low sound you feel with your body, and ultrasound that remains at high sample rates, can be part of the music. **What is bad is when it comes out loud without anyone knowing.** So the kinds are treated differently.

| Kind | Treatment |
| --- | --- |
| Low sound felt with the body (0.5 to 20 Hz) | Not touched. While the window is open, it shows that it is there |
| DC (an offset below 0.5 Hz that does not move) | If it makes up 90 % or more of the energy of the output and is louder than −20 dBFS, only that part is removed, and it is reported |
| Ultrasound (above 20 kHz) | The same |

- The sound is not stopped. What you can hear keeps playing as it is.
- If the input has the same thing, nothing is done (sound put in for measuring, for example).
- A product that does it on purpose writes the reason in `volund.toml`, and then nothing is removed. The user can also choose "do not remove" in the window. The user has the last word.
- Ordinary sound does not change by a single bit. Where to measure is decided by the number of the grid cell, so two exports give the same result.
- Check S22 fails a product that puts out loud DC, low sound or ultrasound that was not in the input. If it is declared, it passes. This also finds filters that run away and leaking DC.
- While ultrasound of about the same level lies on top of loud music, it cannot be told apart from the harmonics of the music. The check also plays quiet sound and silence to find it.
- VOLUND does not claim that speakers are always protected. Where damage starts depends on the equipment.

The 0.5 Hz follows the [lower end](https://webstore.ansi.org/Standards/ISO/ISO26311997) of the international standard for measuring vibration that people feel (0.5 to 80 Hz).

What a prototype showed (2026-12-23, Linux):

- Synthetic sound: all 5 kinds with DC or ultrasound mixed in were found. It did not react once to 12 kinds of proper sound and low sound felt with the body (5 rates from 44.1 to 192 kHz).
- The 132 products of the original code base: with default and random settings, 3 rates and 2 kinds of sound, they were played 3,960 times in all. Only 1 product met the conditions for removal, 9 times, and that was a real bug: when the sound went slightly over 0 dBFS the computation overflowed, and DC at full level kept coming out. The unit tests so far had not found it.
- Cost: about 16 ns for 64 stereo samples, which is about 20 % of one call of the current volume plugin (about 84 ns).
- The limit for low sound is still rough. It also reacted to the tail of a sound that was stopped suddenly. This will be fixed when S22 is made.

### 14.5 Protecting how a sound is made (planned)

This is the same question from the side of the maker. None of it is built yet, except where the table says so, and when it will be is not decided.

A plugin runs on the computer of whoever has it, so its instructions can always be read, by a person or by an AI. **VOLUND does not say "it cannot be decompiled".** It takes away the clues, makes the important parts more work to read, and keeps the most valuable part out of the file.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/guard-en-dark.svg">
  <img src="images/figures/guard-en-light.svg" width="760" alt="On its way from the maker into the file, how a formula was found and the names of the source files stay with the maker. An important function goes in scrambled by a secret number, and gives the same sound. What the plugin is able to do goes in as it is, for everyone to read">
</picture>

| Layer | What it does | Today |
| --- | --- | --- |
| 1 No clues | `forge` replaces the names of source files that the compiler leaves for error messages. The table that turns them back stays with the maker | The names of functions and the places on the maker's computer do not go in. The names of source files do: 102 places in a synthesizer |
| 2 Scrambled functions | The functions that the maker marks go in with another structure, chosen by a secret number that only the maker has | Not there |
| 3 Changes are noticed | The signature (chapter 15) and the license (chapter 16) | Planned in those chapters |
| 4 The secret stays home | Only the resulting numbers go into the product, not how the formula was found, how it was tuned, or what it was made from | A rule for the maker. It can be followed today |

Layer 4 helps the most, then layer 1. Layer 1 is the first one to make.

- The sound does not change by a bit. The checks compare it with the build that is not protected.
- Layer 2 is not for the code that computes every sample, because it makes code slower. It is for what runs when a knob moves, such as finding the coefficients.
- The same code and the same secret number give the same file, so 14.2 still holds for the maker. The record of how it was made says that a number was used, but not which one. Without it, nobody else can build the same file.
- What is hidden is how a sound is made, never what a plugin is able to do. The list of features borrowed from the OS stays as it is, so `assay` and check F06 (14.3) work as before.
- The code of VOLUND is public. How it scrambles can be read too, and the part of a file that is VOLUND can be recognized. That is why a secret number is needed, and why it is the product's own code that has to be protected.
- The file is not encrypted as a whole. Code that unpacks itself while running is likely to be stopped by antivirus programs and by macOS (expected, not confirmed).

How far an AI gets today: in [a review of research on recovering source code](https://arxiv.org/abs/2610.11556) (October 2026), 1 to 13 % of the results for languages other than C ran correctly, against 47 % for C. That does not say how well an AI can explain what the code does, which needs no code that runs.

What was tried (2026-12-26, Linux): in a copy of the VST3 of a synthesizer, all 102 names of source files (6,383 bytes) were replaced by meaningless letters. The official validator passed 47 of 47 checks, as before. The sound was not compared, and Windows and macOS are not confirmed.

## 15. Signing and shipping

- `seal` calls the official tools of each OS. After signing, it always runs the commands that verify as well.
  - macOS: signs with a Developer ID, notarizes, and staples the result.
  - Windows and AAX: you write the signing command in `volund.toml`, so you are not tied to a kind of certificate or a company.
- Keys and passwords are read from environment variables or the OS's keychain. They never appear in settings, records or on screen. With `--dry-run` you can first check only what is missing.
- What `ship` makes: installers, update information with SHA-256, a list of third-party licenses, the changes, the record of how it was made (14.2), and the declaration of the features used (14.3).
- `ship` does not publish. That happens only when you add `--publish` and type the version to confirm.

## 16. License activation and updates (optional part)

- A small signed text file, meant for one-time purchases. It can be verified without the internet (Ed25519).
- It includes the behavior during a trial, the activation window and update notices. Checking for updates is off by default, and nothing is downloaded automatically.
- The marker text, the folder, the server and the public keys are settings. Licenses that have already been issued keep working.
- The private key goes neither into the plugin nor into the repository.

## 17. How the basics are handled

| Item | Handling |
| --- | --- |
| Reporting failures | Included. "What happened" and "what to do next", in Japanese and English |
| `--help`, `--version`, exit codes, cleaning up after Ctrl+C | Included |
| Saving that survives a crash halfway | Included. Written to a temporary file, which then replaces the old one |
| A version number for the saved format, and reading old formats | Included. Check P04 |
| Paths with spaces or Japanese | Included. The tests really use them |
| Validation at every entrance (settings, saved data, presets, messages from the window) | Included, with size limits as well |
| The Enter key that confirms a Japanese conversion | Included. It does not submit in fields such as preset names |
| Handling of secrets | Included. Only environment variables. Sample files contain only the names |
| Pinned dependencies | Included. Version and SHA-256 are fixed |
| Keyboard use of the window and names for screen readers | Included. Check U03 |
| Cleaning up remembered sound | Included. It is kept where only the same user of the same computer can read it, and deleted when the DAW closes |
| Collecting usage data | Not included. The only traffic to the outside is notarization, and update checks a person asked for |
| Automatic updates of the tool | Not included. If it changed by itself, the same thing could not be made again |

## 18. What comes from the original code base

The original code base is the shared part of SW AUDIO by SEVENTHWELL (a set of audio plugins in development, 132 products). It passes automatic checks on Linux, Windows and macOS, but **it has not been tested in real DAWs yet**.

| What moves | Lines | To | What changes |
| --- | --- | --- | --- |
| The CLAP entry | 927 | `src/runtime/`, `src/formats/` | Features only that set of products needs are removed. Numbers are read from `volund.lock` |
| Bridge to the window, presets, scaling | 528 | `src/runtime/` | Fixed names and folders become settings |
| The plugin's window on the 3 OSes | 571 | `src/window/` | The same |
| Parameters, frame, background computation, preset format | 906 | `src/`, `src/runtime/` | The grid is built in |
| Test host | 2,279 | `tool/host/` | Product-specific checks are removed. Results become a report |
| DSP parts | 1,917 | `src/dsp/` | Rewritten in Rust |
| Licenses and updates | 1,157 | `license/` | Markers and names become settings |
| Helper tools for building | 278 | `tool/` | Remade as the `volund` command |

About 8,600 lines in all. What does not move: the DSP of the 132 products, the design of their windows, and the name and logo of the set.

By 2026-12-23, the entry, the parameters, the frame, the test host and the build tool had been made. The DSP parts were made on 2026-12-25. All of them were written anew instead of moving what is in the table, because fitting the old code to the grid and the rules for the numbers would have meant changing more of it than could be kept. The next day they were rewritten in Rust (D1). The rest will be written anew in Rust as well. Only rules, such as the formulas of the curves and the values of Auto gain, are taken over.

This work does not change the code of SW AUDIO.

## 19. The order of work

The next stage does not start until the one before it has passed. Since 2026-12-26, the table in 19.1 says what is made next.

| Stage | What is made | Done when | What a person does |
| --- | --- | --- | --- |
| 0 Design | This design document and the specification | approved | reads and decides |
| 1 Skeleton | `new`, `check`, `forge`, `explain`, the examples, the guide for AI agents, `--json` | the examples run as CLAP and VST3 and pass both validators. G1, G2 | nothing |
| 2 Checks | `temper`, `listen`, `look`, `mcp`, examples broken on purpose, tasks for an AI, checking safety (chapter 14) | G3, G9, G15 | approves the cost of running the tasks |
| 3 AU and AAX | the AU interface, and everything marked "adds" in 9.1 | G4. auval passes | provides the SDK and fills in the checklist in Pro Tools |
| 4 Speed, weight, latency | replay memory, the look of the standard parts (3 proposals shown as images), the light window, the recording switch | G11, G12, G13 | chooses the look and tries it in their usual DAW |
| 5 Swapping and isolation | `live`, the sheath, `assay --run` with restricted permissions | G5, G6 | tries it in their usual DAW |
| 6 Shipping | `seal`, `ship`, the license part, the connection to the user's AI | G7, G10 | provides the certificates |
| 7 Moving over and release | 3 existing products, documentation in English | G8. The first release (0.x) | decides to release |

As of 2026-12-25:

| Stage | Done | Still to do |
| --- | --- | --- |
| 1 Skeleton | Everything, also with the DSP in C, C++ or Zig (specification 6.9). On 6 machines from GitHub (Windows, macOS and Linux, each on x86-64 and ARM64), the 2 examples and the example in the guide are built, pass both official validators, and sound bit-identical (G17). A Linux PC builds for Windows, macOS and Linux in one go | Running in DAWs on Windows and macOS. Building for the other systems on Windows and macOS PCs. Checking what Linux made on real Windows and macOS (G16) |
| 2 Checks | `temper` (41 of 52 checks) and 46 examples broken on purpose. It stops when the sound of songs from previous versions changes. `look`. `listen` | `mcp`, the task collection, the remaining checks, all of chapter 14 |
| 3 AU and AAX | The AU interface. A Linux PC can build AU for the Mac. auval passes with every template on 2 Macs from GitHub, one with Apple silicon and one with Intel | Testing in DAWs on a real Mac. All of AAX |
| 4 Speed, weight, latency | Replay memory (the part in RAM). It was made early to make sure that the promises of the API are enough. Instruments, and effects that receive notes. 36 DSP parts; those with latency also have a way of working with a latency of 0. The light window with the standard layout (CLAP, VST3 and AU; it opened and worked in Ardour on Linux), with 27 looks for the controls and 15 for the meters | The part on the SSD, managing the total of all plugins, opening the window in DAWs on Windows and macOS, the remaining parts, the recording switch, a convolution part |

G14 is checked at every stage, at every change that affects speed.
AAX is in stage 3 because the rules for channel layouts and numbers affect the shape of the API. Changing it later would be expensive.
For the same reason, the promises that replay memory and the recording switch need (where audio state lives, `reset()`, working with a latency of 0) are in the API from stage 1.

### 19.1 The order since 2026-12-26

The stages above say what belongs together. What is made next is decided by this table, from top to bottom. The first row comes before everything else: someone who meets VOLUND for the first time can install it, make a product, see it in the DAW, move its window and keep a sound, without getting stuck. The details are in the issues.

| Order | What | Done when | Issues |
| --- | --- | --- | --- |
| 1 Simply usable | A window put together by the product, help and screen readers, auval, real DAWs on Windows and macOS, the first release | The whole way from installing to keeping a sound works on all three systems | [#29](https://github.com/kajisho5/volund/issues/29), [#33](https://github.com/kajisho5/volund/issues/33), [#36](https://github.com/kajisho5/volund/issues/36), [#38](https://github.com/kajisho5/volund/issues/38) |
| 2 Measuring a finished sound (done) | `listen` for a product, and for a WAV file made by anything: level, peaks, sudden steps, gaps, clipping, DC, spectrum, left and right, and the difference between two files. Every find has its place in seconds and in samples. It measures and does not judge | It finds the faults in samples damaged on purpose, at the right place, except those that the specification says are hidden by the sound around them. It reports nothing in good ones, drums included. 3 minutes in stereo take 5 seconds at most | [#39](https://github.com/kajisho5/volund/issues/39) [#81](https://github.com/kajisho5/volund/issues/81) |
| 3 Other languages (done) | The sound of a product written in C, C++ or Zig. A library with a C header, static and dynamic, that gives other programs the DSP parts | The same sound as in Rust, down to the bit | [#40](https://github.com/kajisho5/volund/issues/40), [#41](https://github.com/kajisho5/volund/issues/41) |
| 4 Inside other programs (done) | A build without a window. The host can turn off the replay memory. Several products in one file. A program that runs without a DAW | The sound does not change by a bit | [#47](https://github.com/kajisho5/volund/issues/47), [#49](https://github.com/kajisho5/volund/issues/49), [#50](https://github.com/kajisho5/volund/issues/50) |
| 5 More kinds of products | Samples, convolution and linear phase, note output and changes for each note (MPE), several outputs and side-chains, curves that can be dragged | One template for each kind, which passes every check | [#42](https://github.com/kajisho5/volund/issues/42), [#43](https://github.com/kajisho5/volund/issues/43), [#44](https://github.com/kajisho5/volund/issues/44), [#45](https://github.com/kajisho5/volund/issues/45), [#46](https://github.com/kajisho5/volund/issues/46) |
| 6 While making it | `live`, `mcp`, the recording switch | Chapters 7 and 10 | [#48](https://github.com/kajisho5/volund/issues/48), [#51](https://github.com/kajisho5/volund/issues/51), [#52](https://github.com/kajisho5/volund/issues/52) |
| 7 More places | 3 or more channels and 64 bits, LV2, iPhone and iPad, Android, the web, ARA, systems without the standard library of Rust, and stages 3, 5 and 6 above | Each one is decided when its turn comes | [#54](https://github.com/kajisho5/volund/issues/54), [#55](https://github.com/kajisho5/volund/issues/55), [#56](https://github.com/kajisho5/volund/issues/56), [#57](https://github.com/kajisho5/volund/issues/57), [#58](https://github.com/kajisho5/volund/issues/58), [#59](https://github.com/kajisho5/volund/issues/59), [#60](https://github.com/kajisho5/volund/issues/60), [#61](https://github.com/kajisho5/volund/issues/61), [#79](https://github.com/kajisho5/volund/issues/79) |

Two promises hold for rows 3 and 4, because breaking them later would break the programs of others:

- **VOLUND leaves the program it is linked into alone.** Today `sin`, `pow` and the other math functions of VOLUND (D16) have the names of those of the OS. In a plugin nobody notices, since a plugin shows only its entry points. In a static library they would take the place of the functions of the whole program. So everything a library shows begins with `volund_`, and nothing else is visible.
- **There is one way to compute the sound.** The library, the other languages and the build without a window go through the same code as the plugin, and the checks compare them down to the bit.

## 20. Risks and open questions

| Risk | What is done about it |
| --- | --- |
| The additions for AAX are not accepted by the original project | They are kept as patches. Each has a check and is tested at every update |
| Problems appear that only show in the real Pro Tools | Stage 3 comes early |
| It is a lot for one person to maintain | The promised API is limited to what `lib.rs`, `effect.rs`, `params.rs`, `memory.rs` and `surface.rs` in `src/` show. There is no promise of compatibility before 1.0 |
| The list of OS functions has to be maintained | Even if a new Rust uses a name that is not in the list, it can be inferred and built, with a warning. The list is made again from the names the standard library uses |
| The math functions have to be maintained | Changes in those of the OS have no effect. After a change, the test that goes through every f32 input is run |
| The original code base has not been tested in real DAWs | From stage 3 on, every stage is tested in DAWs and recorded |
| Replay memory helps less than expected, or writes a lot to the SSD | Only heavy products are remembered. How often it helps and how much it writes are measured, and it is decided again in stage 4 |
| Drawing and screen reader support for the light window have to be maintained | Every part is drawn with the same few lines and shades, and tests paint every one of them on both backgrounds |
| The result of `assay` is taken as a guarantee of safety | The word "safe" is never shown. What could not be examined always stands next to the rest |
| The protection in 14.5 is taken to mean that nobody can read a product | It is never called more than "more work to read". Its limits stand next to it |
| Ultrasound or DC is removed from proper sound | Only when it makes up 90 % or more. Products that do it on purpose, and users, can turn it off |
| An AI learns to write code that slips past the checks | More and more examples broken on purpose are added. Records of relaxed limits are always shown |
| There is other software with the same name (a game engine and a C++ build tool, both small) | The trademark and the name are looked into before the release is announced |

Not confirmed yet:

- Whether AAX for macOS can be signed without a Mac.
- The price of PACE's cloud signing.
- How a WebView behaves inside Pro Tools.
- The round trip time of isolation (Windows and macOS, a real PC).
- Which DAWs forbid child processes.
- The memory of a window (Windows and macOS), and the memory of the light window.
- Whether the recording switch reaches the others when a DAW puts plugins into separate processes.
- The pass rate of G9. 80 % is the goal and has not been measured.
- Whether building on a Windows or macOS PC gives the same file, and whether removing the signature gives back the original file.
- Whether the builds for Windows and macOS made on a Linux PC run on the real OS (the x64 build for Windows passed the checks on Wine, and the ARM build for Linux on QEMU; for macOS only the form of the files was checked; builds made on the OS itself passed the checks on real Windows and macOS).
- How to run a plugin with restricted permissions on Windows and macOS.
- How much more work the layers of 14.5 are for a person or an AI, and what antivirus programs make of them.

## 21. Record of approvals

- 2026-12-22: approved to proceed with this design. "Nothing is computed from the second pass on", "light windows" and "the recording switch" were added.
- 2026-12-22: decided to make the DSP and the tools before the look. Always comparing with existing frameworks and coming out ahead was added as a condition (G14).
- 2026-12-23: "safety you can check" was added as a pillar (chapter 14). Decided that low sound felt with the body is kept, not stopped.
- 2026-12-24: out of 3 proposals shown as images, the look "drawn with lines only" was chosen for the standard parts, on both a white and a black background. The light window may use the GPU.
- 2026-12-25: approved the look of the standard window (11.2) and putting it into main.
- 2026-12-26: decided that VOLUND being simply usable comes before everything else, that what other programs need from it is added, and that everything other frameworks can do and VOLUND cannot is to be made as well (19.1).
- 2026-12-26: "protecting how a sound is made" (14.5) was added to the design only. Making it is not decided.
- 2027-01-01: D3 was changed. A window is put together in `volund.toml`, and parts of your own are drawn in Rust. A page in HTML is still planned, for later (11).
