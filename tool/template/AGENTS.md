# @NAME@

An audio plugin made with VOLUND. The DSP is written in Rust.
Before you write anything, run this and read it. The settings, the Rust API, the rules and an example are all in one place.

```bash
volund docs guide
```

Filters, distortion, compressors, reverb and other parts are in `volund docs parts`: look there before you write your own. Look anything else up by word, as in `volund docs latency`.

Before you make something new, or add something that moves between states (a button that stays on, a recording, a voice), write its blueprint first. How to do it is in `volund docs blueprint`.

## Where to make changes

| File | Contents |
| --- | --- |
| `volund.toml` | The product and its parameters. This is the only place to add or change a parameter |
| `src/lib.rs` | The DSP |
| `volund.lock` | The record of the parameter numbers. The first `volund check` makes it. Neither people nor AI edit it. Commit it together with `volund.toml` |
| `Cargo.toml` | The settings of the Rust project. You normally leave it alone. cargo makes `Cargo.lock`; commit that as well |
| `tests/states/` | Songs of released versions and records of their sound. `volund temper --record` writes them. Neither people nor AI edit them. Commit them |
| `build/` | What was built. Do not commit it |

## How to work

1. After a change, run `volund check` (settings and numbers), `volund forge` (build) and `volund temper --quick` (tests), in this order.
2. Every problem comes with the place, the cause and the fix. `volund explain C03` tells you what a code means. Every command takes `--json`, for output that machines can read.
3. When a check does not pass, do not work around it. Tell a person.
4. When you release, run all the checks (`volund temper`) and then `volund temper --record`, which keeps songs of the current version and their sound. From then on, check S14 stops you if a change alters the sound of those songs.

## Rules for the DSP

- Compute coefficients in `control()` (every 32 samples) and audio in `process()`. `reset()` clears the audio state.
- These three run on the audio thread. Do not allocate memory, take locks, touch files or print in them.
- Buffers whose length depends on the sample rate come from `setup.buffer::<f32>(n)` in `prepare()`. Do not use `Vec` or `Box`.
- Read a parameter as `p.<id>` (dots in the id become `_`). `.at(i)` is the value at sample i, `.gain(i)` is that value turned from dB into a gain, and `.now()` is the value at the start of the grid cell. For steps, write `p.shape == Shape::Hard`.
- If you add latency, return its true length from `latency()`. If sound remains after the input stops, return its true length from `tail()`.
- The frame takes care of Mix, Output and Bypass. Do not write them yourself.
- Do not use `unsafe`, and do not remove `#![forbid(unsafe_code)]`.

## What only people do

- Changing the range, curve or order of steps of a parameter after `volund.lock` has been committed (`volund check --break`). Adding a parameter under a new id needs no person.
- Changing the sound of songs from previous versions on purpose (raise `version` in `volund.toml`, then `volund temper --record`).
- Relaxing the limit of a check (`[[temper.allow]]` in `volund.toml`).
- Signing and releasing.

Keep keys, certificates and the AAX SDK out of this folder.
