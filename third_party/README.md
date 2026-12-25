# third_party

VOLUND uses no one else's libraries. The definitions of the interfaces to the DAW (the order of the structures and the numbers), however, were transcribed into Rust from the official headers below. Their licences are kept here.

| Transcribed from | What was used | Version | Transcribed to | Licence |
| --- | --- | --- | --- | --- |
| [CLAP](https://github.com/free-audio/clap) | The parts of `include/clap` that are needed | 1.2.10 (195b42a) | `src/formats/clap/abi.rs` | MIT (`clap/LICENSE`) |
| [VST 3 SDK](https://github.com/steinbergmedia/vst3_pluginterfaces) | The parts of `pluginterfaces` that are needed | 3.8.0 build 66 (31d6eeb) | `src/formats/vst3/abi.rs` | MIT (`vst3/LICENSE.txt`) |

The letters in the windows use the shapes of [Geist](https://github.com/vercel/geist-font) (SIL Open Font License 1.1, `geist/OFL.txt`). `src/view/geist.bin` holds the outlines of 549 letters, digits and symbols and the spacing between them, taken from the published Geist (the variable font, version 1.900, in `geist` 1.10.0 on npm) and packed small. Lines that several letters share, such as e and é, are there once. It has the shapes at weight 450 and the difference up to 650. The shapes were not changed. The copyright notice is included, so it also stays inside the plugins that are built.

`cargo test` looks for mistakes in the transcription. It puts the official headers through a C++ compiler, gets the sizes (`sizeof`) and positions (`offsetof`), and compares them with ours.

The definitions of the AU interface (`src/formats/au/abi.rs`) are not a transcription. They were written here, after checking the numbers and the order against Apple's AudioUnitSDK (Apache License 2.0) and published Rust definitions (objc2-audio-toolbox). No file of Apple's development kits is used.
