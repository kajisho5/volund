# A host of your own

[日本語](README.ja.md)

A small program in Rust that plays a VOLUND product without a DAW, a window or a sound device, and checks the sound bit by bit. It uses CLAP and nothing else: no crate, and nothing of VOLUND. Read it as a worked example, or take parts of it into your own host.

## Try it

`volund repeat --record` keeps the sound of a product in a folder, with the state, the moves and the notes that made it. The host plays that folder and compares.

```bash
volund repeat take --record --input a.wav --set gain=-6     # in the folder of the product, after volund forge
rustc --edition 2024 -O examples/host/main.rs -o host       # in the folder of VOLUND
./host "path/to/Plain Gain.clap" path/to/take
```

```text
com.example.plain-gain: [2] channels in, [2] out, latency 0, tail 0
as it was kept: same
again, in blocks of 1024: same
saved, loaded into a new one, with a pause, in blocks of 37 and 256: same
memory asked for while playing: 0 times
```

The exit code is 0 if everything was the same, 1 if something differed, and 2 if it could not be played.

## The order of the calls

| Step | What the host calls | Thread |
| --- | --- | --- |
| Open the file | Find `clap_entry`, then `init(path)` once, `get_factory()`, `create_plugin()` with the id, and `init()` of the plugin | Main |
| Look at the ports | `clap.audio-ports`: how many channels go in and out. An instrument has no input. The second input is the side-chain | Main |
| Bring the sound back | `clap.state`: `load()`. Do it before the start, so that no block sounds with the old settings | Main |
| Nothing at the side-chain | `clap.audio-ports-activation`: `set_active(input, 1, false)` before the start. Silence would be something else: a compressor would listen to it | Main |
| Start | `clap.render`: `set(offline)` if the sound goes to a file. Then `activate(rate, 1, longest block)`, and `clap.latency` and `clap.tail` can be asked | Main |
| | `start_processing()` | Audio |
| Each block | `process()` with the sound, the events in the order of their time, and the place in the song | Audio |
| Between blocks | `on_main_thread()` if the plugin asked for it. If it asked for a restart, stop and start it again | Main |
| From the start again | `reset()` clears what still sounds. The knobs stay where they are, so load the state too | Audio |
| A pause | `stop_processing()`, later `start_processing()`. What was sounding goes on | Audio |
| The end | `stop_processing()` | Audio |
| | `deactivate()`, `destroy()`, and `deinit()` of the file when no plugin of it is left | Main |

This program does all of it on one thread, one call after another. That is allowed offline. With a sound device, the calls marked Audio belong to the thread of the device, and that thread must not ask for memory, wait for a lock or open a file. `Player::block()` keeps to this: everything is made beforehand, and the program counts to make sure.

- **Latency.** What comes out is that many samples late. Leave them out at the start, or move the other tracks back.
- **Tail.** Go on with silence for that long after the input has ended. `u32::MAX` means that it never ends.
- **Events.** The time of an event is counted from the start of the block. At the same time, turn the knobs before you press the keys. A knob takes effect from the next grid cell, which is counted from the start of the sound and not of the block, so the length of the blocks does not change the sound.

## If it differs

- It is another sound. Compare `engine` in the record next to the plugin (`Plain Gain.clap.json`) with the one in `repeat.toml`.
- Another sample rate, other values of the knobs, or a side-chain that is connected in one and not in the other.
- The render was not marked as offline. A product that computes in the background is then allowed to be late.
- The product keeps something that is neither saved nor cleared by `reset()`. `volund repeat` looks for this.

## What you can rely on

CLAP is what VOLUND promises to other hosts. The host inside the tool (`tool/host/`) is for its own checks, and changes without notice. These are extra, and a host works without them: the record of the sound (`docs/spec.md`, chapter 13), starting in the middle (8.4), and turning the replay memory off (chapter 13).

Not in this example: MIDI and the movements of each finger, notes that the plugin sends, its window, and more than one plugin.
