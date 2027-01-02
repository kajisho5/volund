# Changes

[日本語](CHANGELOG.ja.md)

What changed for people who make plugins with VOLUND. If your project needs a change too, it says what to do. What stays the same from version to version is in [chapter 21 of the specification](docs/spec.md).

## 0.1.0: not released yet

The first release.

**What you can do**

- Make an effect or an instrument, starting from one of 20 templates, and get CLAP, VST3 and AU from one project.
- Instruments can read the bank and program selected on each channel from `Note.program`. See `examples/gm` for a SoundFont player.
- Build for Windows, macOS and Linux on one computer. Rust 1.91 or later is all you need.
- Use 36 DSP parts: filters, distortion, compressor, reverb, convolution, linear-phase EQ, echo, pitch, measurement, voices for a synth and more. The sound is the same to the last bit on every system.
- Get a window made from your parameters, with more than 200 parts to choose from. It has presets, undo of a knob by a double press, a light and a dark look, and names in most languages.
- Put the window together yourself when you want to: `[[place]]` says where each part goes, and a part of your own can be drawn in Rust, in the product. `volund look --places` writes the window as it is now, to start from.
- Put a curve in the window that is dragged with the mouse: an equalizer, a compressor or the shape of a note (`look` in a `[[place]]`). It moves your parameters, and the DAW records them as if knobs were turned. The templates `eq` and `compressor` have one.
- Put a keyboard in the window of an instrument to play it with the mouse. It also shows the notes from the DAW (`look = "keyboard"`; the template `synth` has one). And in any product, compare two states of all its parameters with A and B (`look = "compare"`).
- Let the user choose a recording: a WAV is dropped on the window or chosen there, and is found again when the project is opened (`[[file]]`). If it is gone or has changed, the product is silent and says so. The template `sampler` plays one from a keyboard.
- See which files a saved sound needs before it goes to another computer, and which are missing or have changed: `volund assets`. A host can ask through CLAP.
- See what a knob does: its `help` comes up when the mouse rests on it. Screen readers on Windows and macOS find, read and change everything in the window.
- Let a single note be bent, pressed and slid while it sounds, from an MPE keyboard or from a line drawn for that note in the DAW (`audio.mpe`). The synth template does it.
- Let an instrument take care of the pedals itself: how deep the sustain, sostenuto and soft pedals are, the moment the finger really leaves the key, and All Sound Off (`audio.pedals`).
- Send notes to other instruments, at exact samples and without ever leaving one hanging (`audio.midi_out`). A product can also do only that, like the arpeggiator template (`note-effect`).
- Give an instrument up to 15 more outputs, so that each drum goes to a track of its own (`[[output]]`). The drums template does it. An effect can have up to 3 more side-chains (`[[sidechain]]`).
- Write the sound in C, C++ or Zig instead of Rust, with `volund new --core c`. The DSP parts can be used there too.
- Use the DSP parts in programs that are not made with VOLUND, in C, C++, Python, Swift and more, with `volund library`.
- Test the finished plugin with `volund temper`, and find out what to do about each problem with `volund explain`.
- Measure how your plugin sounds, or any finished sound, with `volund listen`: level, distortion, frequency response, aliasing, clicks and more.
- Tell two builds apart that have the same version: a record next to each plugin says which source its sound was made from.
- Keep a sound with the state, the moves and the notes that made it, and play it again on another computer to see whether it is the same to the last bit: `volund repeat`.
- Play a product from a host of your own: `examples/host` is a small one for CLAP, with the order of the calls and the thread of each.
- Show a part in the window of your own program, or on a page in a browser, with `volund::surface`: `examples/surface` does both. The pictures are the same in every pixel.
- Let a host start in the middle of a song and get the same sound to the last bit: a product can promise how many samples back it looks (`history()`), the host can ask for it, and S23 tries it out.
- Put the test results of several systems side by side: `volund gather` makes a table for each product, and says "bit-identical" only if nothing failed, was skipped or is missing.
- Let a preset carry numbers that are not knobs: a `[[saved]]` row with `preset = true` goes into it. `volund.lock` records how many numbers each row has, and `volund check` stops a change that saved songs could not be read with.
- Put several products into one file per format. Every host lists each of them, and the file is hardly larger than that of one product. Products written in C, C++ and Zig can go in too.
- Leave the window out for games and other programs with `volund forge --no-window`. The file gets about 40 % smaller, and the sound is the same.
- Make a program that runs without a DAW, for Windows, macOS and Linux, with `volund forge --format app`. It has the same window and the same sound as the plugin, and a row below the window for choosing the devices.
- Write a blueprint before the code: `volund docs blueprint` shows how, with tables that leave no case out and a test that visits them all.
- Put a plugin where your DAW looks with `volund forge --install`, and take it out again with `--uninstall`.

**What to know before you use it**

- It has been tried in a DAW only on Linux. On Windows and macOS, the official validators pass on machines from GitHub, but nobody has opened a plugin in a DAW there yet.
- The API and `volund.toml` may still change before 1.0. The numbers of the parameters, saved projects and presets stay readable.
- Not there yet: AAX, signing, licensing, `volund live` and `volund mcp`.
