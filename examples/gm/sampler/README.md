# Library Player

[日本語](README.ja.md)

Use your own WAV files and SoundFonts. Each instance plays one file at a time. Add more instances for simultaneous files. The companion tool `shelf` registers files locally. You can add sounds without rebuilding the plugin.

## Build once

Run these commands in the VOLUND repository. Replace the paths with files you have permission to use. If you already have the plugin and `shelf`, skip compilation and use the registration commands with your copy of the tool.

```bash
cargo build --bin volund
rustc --edition 2024 -O examples/gm/shelf.rs -o /tmp/shelf
/tmp/shelf add 1 /path/to/bank.sf2
/tmp/shelf choose 2
/tmp/shelf build library-player 1
./target/debug/volund forge -C library-player
```

The optional last number in `build` pins a default sound by identity. The plugin ID includes a prefix of that identity. Omit it for an initially silent player. Neither samples nor local paths go into the generated project. Keep private indexes out of source control.

## Play

1. Run `shelf` by itself for a file picker and the first free slot. You can also pass a file path. The picker uses the system dialog through PowerShell on Windows, AppleScript on macOS, and Zenity or Python 3 with Tk on Linux. It runs separately from the DAW.
2. Open or reactivate the plugin after registering or moving files. It reads the index during preparation. Select **Slot** (1–128), then press **Use slot**. The **Active slot** readout shows the current file. Choosing an unavailable slot fills the line of **Check file** and keeps the previous selection.
3. Play notes on the keyboard. For WAV, **Root from file** reads the root key from the file's smpl chunk or uses 60 if absent. Choose **Root from knob** to set it with **WAV root**. For SF2, choose a map from the list (**GM map** at first), then use **Bank MSB**, **Bank LSB** and **Program**. All three numbers run from 0 to 127.
4. Save the DAW project. The file's SHA-256 and any bank overrides determine its identity. On another machine register the same file and rules in any slot before opening the project. A missing or changed sound is silent and fills the line of **Check file**. A missing SF2 preset or region fills the line of **Missing note**.

## Bank selection

CC0 and CC32 prepare a bank per channel. Program Change applies it to new notes on that channel and supersedes the manual numbers until reset. Use raw MIDI in CLAP or MIDI in AU. For VST3 use the manual controls. Replay MIDI selections after a seek or reload.

| Map | Incoming MSB and LSB | SF2 bank used |
| --- | --- | --- |
| GM | 0, 0 | 0, or 128 on channel 10. Other addresses use Raw |
| GM2 | 121, n or 120, n | n for melodic sounds or 128 + n for kits. 0, 0 follows GM |
| GS | n, 0 | n, or 128 + n on channel 10 |
| XG | 0, n or 127, n | n or 128 + n. 0, 0 on channel 10 selects 128. Special addresses 64, 0 and 126, 0 select 64 and 126 |
| Raw | h, l | 128 × h + l |

These are bank addressing conventions. Availability depends on the file. This does not emulate a hardware module, SysEx resets, proprietary effects or vendor sound sets. The [GM player's SF2 limits](../README.md) apply. Unknown addresses are silent. `shelf presets 1` prints the Raw addresses and program names actually present.

For a different layout, supply a UTF-8 map when registering the file. One line gives the mode, incoming MSB, incoming LSB and destination SF2 bank. Explicit rows override the table on every channel. Use only destinations present in your file. A changed map makes a new identity.

```text
GM2 121 1 8
GS 8 1 8
XG 0 8 8
```

## Check and restore

```bash
/tmp/shelf add 3 /path/to/variations.sf2 /path/to/map.txt
/tmp/shelf list
/tmp/shelf presets 3
/tmp/shelf audit 3
/tmp/shelf relink 3 /new/path/to/variations.sf2
```

- `list` prints a TSV inventory with slot, role, external location type, identity, file digest and status. It omits paths and reports broken links. The local `.slot` files contain private paths. The default folder is `~/.volund/library`. Set `VOLUND_LIBRARY` to the same absolute folder for both programs to override it.
- `relink` accepts identical content. Register a different file in a free slot. Only redistribute files whose terms permit it.
- `audit` tests the first region of each SF2 preset for finite, nonzero output during 0.5 seconds at 48 kHz. It picks the closest key and velocity in that region to 60 and 100. Slow attacks can fail the probe. For WAV it checks the decoded frames for nonzero data.
- Files load in slot order with a combined 256 MiB budget per instance. Each file counts as the larger of its file size and the decoded audio plus SF2 regions. Temporary buffers and index overhead are extra. `shelf` refuses a file that does not fit beside those already registered, including those that are missing right now.
- WAV supports one or two channels, integer PCM at 8, 16, 24 or 32 bits and floating point at 32 or 64 bits. Rates range from 8 to 384 kHz. The limit is 16,777,216 frames. Playback uses linear interpolation and a 10 ms release. Samples play once. Up to 128 voices play at once.
