# GM Player

[日本語](README.ja.md)

See [Library Player](sampler) to switch between SF2 and WAV files and use GM2, GS or XG bank addresses.

Play a GM SoundFont on 16 MIDI channels. Use a bank you have permission to use. Check its license separately before sharing it. The generator copies the player source, a SHA-256 digest and a list of sounds into a new project. The path and samples stay on your computer.

## Build and play

From the VOLUND repository, choose an absolute path and a new project directory.

```bash
cargo build --bin volund
export VOLUND_GM_SF2=/absolute/path/to/your-bank.sf2
rustc --edition=2024 -O examples/gm/select.rs -o /tmp/select-gm
/tmp/select-gm "$VOLUND_GM_SF2" gm-player
./target/debug/volund forge -C gm-player
./target/debug/volund temper -C gm-player
```

Open the plugin from `gm-player/build` in a DAW started with the same environment variable. On another computer set the variable to the local copy of the same file. GM Player 0.1.0 checks the whole file against `bank.sha256` at preparation. If it cannot load that bank, it stays silent and shows `Check SF2`. Restore the file and reopen the plugin. To change banks, generate a new project. Its plugin ID includes the first 24 digits of the digest.

- Choose 1–128 with Program. The short labels come from the file. See `programs.tsv` for bank, program (0–127) and name.
- On a channel receiving MIDI, CC0 and CC32 prepare the bank. Program Change selects that bank and sound for subsequent notes. Channel 10 uses bank 128 when bank 0 is selected. It starts on kit 0. If a preset, key or velocity is absent, `Missing note` lights until a successful press.
- Use CLAP with raw MIDI, AU MIDI or the standalone MIDI input for channel changes. In VST3 use Program. The host must replay MIDI selections on seek and reload. The plugin saves the manual setting. It does not save held notes.

## Limits and checks

The reader accepts uncompressed 16-bit SF2 up to 256 MiB. It checks sample bounds, loops and zone references. It limits each preset to 4096 regions and the whole traversal to 131072 zones. Loading, hashing and voice allocation happen during preparation. Each instance holds its own PCM. The oldest voice gives way at 128 voices.

The player uses the sample rate, root note, tuning offsets and scale of each region with standard MIDI tuning (A4 = 440 Hz). It uses linear interpolation, key and velocity layers, loops, pan, gain, a two-pole low-pass filter with fixed cutoff and resonance, exclusive groups and a simplified volume envelope with up to 10 seconds of release. Bend is shared. Modulators, filter sweeps, effects, LFOs and modulation envelopes are ignored. The selector prints ignored generator numbers. Zones without an instrument or sample and presets without a playable region are skipped and counted. A bank may sound different in another player.

Run the selector with only the file to check it. At 48 kHz and velocity 100 it checks half a second for finite, nonzero output on key 60 of each of the 128 programs in bank 0 and keys 35–81 of drum kit 0. It reports the same keys for any other kits in bank 128. Other velocities are untested. Run `cargo test --test all gm::` for synthetic tests including identical output after reopening.

With the locally installed TimGM6mb bank (GPL-2.0, 136 presets, 5,764,336 PCM bytes) all 175 required checks passed. All eight kits played all 47 keys. The Linux CLAP build produced 128 distinct stereo outputs for the 128 programs on the test note. On Linux x86-64 with Rust 1.101.0 and `-O`, one second of 16 parts at 48 kHz took 12.32 ms of process CPU time and 22.61 ms elapsed (separate medians of five runs under build load, loading excluded). Peak resident memory for the selector including loading was 18,808 KiB. The benchmark presses key 60 at velocity 100 on all channels, using the channel index as the program except for drum kit 0.
