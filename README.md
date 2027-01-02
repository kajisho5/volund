# VOLUND

[日本語](README.ja.md)

**A Rust framework for building and testing audio plugins.**
Write your DSP once and get CLAP, VST3 and AU plugins. Build for Windows, macOS and Linux on a single machine, and get sound that is bit-identical on all of them. One command tells you whether the result really works. The tools are the same whether a person or an AI agent writes the code.

> **Early stage.** Not ready for real products yet. VOLUND makes effects with a standard window, and they have only been tried in a DAW on Linux, not yet on Windows or macOS.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/first-blade-dark.png">
  <img src="docs/images/first-blade-light.png" width="532" alt="The window of the example plugin First Blade: the name of the sound at the top, knobs for Drive, Tone, Mix and Output, and a choice between Soft and Hard">
</picture>

The window VOLUND makes for the example [First Blade](examples/first-blade). There is no drawing code in the product: the window is built from the parameters.

The name comes from the legendary smith who made famous swords. You `forge` a plugin, then `temper` it to test it.

## A complete plugin

This is all the DSP code for a plugin that changes the volume.

```rust
use volund::prelude::*;

volund::params!(); // generated from volund.toml

#[derive(Default)]
struct PlainGain;

impl Effect for PlainGain {
    type Params = Params;

    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * p.gain.gain(i);
            }
        }
    }
}

volund::plugin!(PlainGain);
```

Knobs go in `volund.toml`, next to the product name and the other settings.

```toml
[[param]]
id      = "gain"
name    = "Gain"
help    = "Volume. At 0 dB the input passes through unchanged"
unit    = "dB"
min     = -60.0
max     = 12.0
default = 0.0
```

VOLUND handles the conversation with the DAW, smooth knob movement, saving and loading settings, and bypass. Your code needs no `unsafe`. If the DSP code panics, that one plugin goes silent and the DAW keeps running.
The whole plugin is in [examples/plain-gain](examples/plain-gain).
See [examples/gm](examples/gm) to play all 128 GM programs and percussion with your own SoundFont.

## Getting started

You need [Rust](https://rustup.rs) 1.91 or later. VOLUND is written entirely in Rust and uses no third-party libraries.

```bash
cargo install --git https://github.com/kajisho5/volund

volund new first-blade    # create a project: a distortion effect that already works
cd first-blade
volund forge --install              # build it and put it where your DAW looks
volund temper --quick               # test it
```

Now have your DAW scan its plug-ins again, and First Blade is in the list. The files are in `build/` too. `volund forge --uninstall` takes it out again.

Messages are in English. Add `--lang ja` to any command for Japanese; with `volund new`, it also puts the comments and help texts of your new project in Japanese.

You can also build for other systems on the same machine. You don't need a Mac or Visual Studio. If something is missing, `volund doctor` shows the command that installs it.

```bash
volund forge --target all              # Windows, macOS and Linux, in separate folders such as build/windows/
volund forge --target windows macos    # only the ones you pick
```

You edit two files: `volund.toml` for the product and its knobs, and `src/lib.rs` for the DSP. It is an ordinary Rust project, so `cargo` and code completion in your editor work as usual.

The DSP can also be in C, C++ or Zig: `volund new first-blade --core cpp` makes a project with `src/core.cpp`. Everything else stays the same, and so does the sound. The ready-made DSP parts can be used there too.

| Command | What it does |
| --- | --- |
| `volund new` | Creates a project from a template. `--template` offers 20 kinds, including an EQ, a compressor, a reverb, a delay, a synth, a sampler, drums and an arpeggiator. `--core` picks the language of the DSP |
| `volund check` | Checks the settings and the numbering of the knobs in a few seconds |
| `volund forge` | Builds CLAP, VST3 and AU (AU is for macOS). `--install` puts them where your DAW looks. `--target` builds for other systems too. `--format app` makes a program that runs without a DAW |
| `volund temper` | Runs 37 checks on the finished plugin. Runs `clap-validator` and `vst3-validator` as well if you have them, and `auval` on macOS |
| `volund listen` | Sends test sounds through your plugin and returns level, distortion, frequency response, aliasing, latency, attack and release in numbers and images. `--compare` says what is different from an earlier build. `--file` measures a finished sound, with the exact place of every click, gap and clipped peak |
| `volund library` | Makes a library of the DSP parts for programs in C, C++, Python, Swift or any language that can call C. The sound is the same to the last bit |
| `volund explain` | Takes the code of a check and explains the cause and the fix |
| `volund docs` | Looks up the documents for the version of the tool, by chapter or by word |
| `volund doctor` | Tells you what this computer still needs, with the command that installs it |

## Goals and current state

| Goal | Now |
| --- | --- |
| CLAP, VST3, AU and AAX from one code base | CLAP, VST3 and AU work (AU passes `auval`, Apple's own check, but has not been tried in a DAW yet). AAX is still to come |
| Build for Windows, macOS and Linux on one machine | Works on a Linux PC. On Windows and macOS PCs, building for that system works; building for the others has not been tried yet |
| The same sound, however the DAW splits the audio into blocks | Done |
| Sound that is bit-identical on every OS and CPU | Done. Confirmed on Windows, macOS and Linux, on both x86 and ARM |
| A new version of your plugin does not change the sound of existing songs | Done. If the sound changes, the test stops you. If you meant it, a person has to approve it |
| No need to write filters and reverbs from scratch | 36 DSP parts are done: filters, distortion, compressor, reverb, convolution, linear-phase EQ, echo, modulation, measurement, voices for a synth and more |
| Heavy processing is not computed again when the same passage plays a second time | Done for results kept in memory. Keeping them on the SSD is still to come |
| An AI agent can build a plugin and check its own work | The guide, the checks and `volund look`, which draws the window into an image, are done. `volund listen` tells it in numbers how the plugin sounds, and what is in a finished sound. Connecting it to an AI app is still to come |
| Save a sound under a name, and get it back in any DAW | Done: the window has the list, and a product can come with sounds of its own. Confirmed in one DAW on Linux |
| One switch removes the added latency while recording | Still to come |
| Opening the window takes little memory | Done for windows that line up by themselves or are put together in `volund.toml`, with parts of your own in Rust (it opened and worked in Ardour on Linux; not tried yet in DAWs on Windows and macOS). Its memory has not been measured yet |
| You can check for yourself what is inside a plugin by someone you don't know | Design only |
| Signing, distribution and updates, all from the command line | Still to come |

Every change is tested on 6 machines from GitHub: Windows, macOS and Linux, each on x86 and ARM. On all of them the example plugins are built, pass VOLUND's checks and the official CLAP and VST3 validators, and sound exactly the same as when they were recorded on Linux, down to the last bit. In a DAW they have only been played on Linux, in Ardour. The AU build has only passed tests against a stand-in for macOS.

## Documentation

- [Guide for AI agents](docs/ai.md): everything you need to make a plugin, in one file. Start here, whether you read it yourself or hand it to an AI
- [DSP parts](docs/parts.md): filters, reverb and the rest, how to use them, and what has been verified
- [Window parts](docs/window.md): how to pick knobs, buttons, meters and graphs, and how to make new ones
- [How to write a blueprint](docs/blueprint.md): what to decide before you write code, for a product of your own. With tables that leave no case out, and a test that visits them all
- [Design](docs/design.md): what is being built, why, and in what order
- [Specification](docs/spec.md): how everything behaves
- [Contributing](CONTRIBUTING.md): reporting bugs, proposing ideas and sending code. For security problems, see [Security](SECURITY.md)

## License

[Apache License 2.0](LICENSE). The license does not cover the use of the VOLUND name. The definitions of the CLAP and VST3 interfaces were copied from the official headers ([third_party](third_party/README.md)).

The AAX SDK is not included in this repository. You get it from Avid yourself.
