# AGENTS.md — VOLUND

A framework for audio plugins. All of it is written in Rust (1.91 or later), without anyone else's libraries.

[日本語](AGENTS.ja.md)

## Sources of truth

| What | Where |
| --- | --- |
| The aim, the decisions and their reasons, the order of work, what counts as done | `docs/design.md` |
| Behaviour, formats, the API, the checks, the limits | `docs/spec.md` |

- When they disagree with the code, stop and correct the document first. If you change behaviour, change `docs/spec.md` in the same commit.
- English comes first: documents, figures, messages, comments and the names of tests. The Japanese translations are in `docs/ja/` and in the files ending in `.ja.md`. Change them in the same commit (the `english` tests find what is out of step).
- When you add or change a mechanism, always put a figure in the design document, in both languages. Draw it in `src/tests/figure.rs` and write it out with `VOLUND_FIGURES=write cargo test --lib figures_`. The figure alone has to show the flow; describe the same flow in words in its `alt`.
- When you add or change a variable shared between threads (the ones in `src/runtime/atom.rs`), write its steps in `src/tests/order.rs` and compare them with the real code.
- When you add or change something that moves between states (a key, resting, a button), write every cell of "state now × what happens" in a `const fn` table, and have both the real code and the figure read that table (the model is `next()` in `src/runtime/keys.rs`). Do not use `_` for the rest. Add a test that runs every order through the real code, then break it on purpose and see that the test finds it.
- When you find a bug, correct the design before the code: find the cell that was missing, add the situation or the event, write a test that fails, and only then fix it (12.1 in the design document).
- What to make next is the first unfinished row of the table in `docs/design.md` 19.1. Do not start a row while the one above it can still be worked on.
- For a change that affects speed, measure before and after under the same conditions. If it loses to an existing framework, fix it or report why (G14 in the design document). The number of instructions in a block has a budget (`cargo test --profile weight --lib weight_ -- --ignored`, 7.8 in the design document). If you raise it, give the reason in the PR.

## Rules

- Write short, plain sentences. `AGENTS.ja.md` has the choice of words for the Japanese texts.
- Keep facts, guesses and what you have not checked apart. Never write a number you did not measure as if you had.
- Do not relax a check to make it pass. If one has to be relaxed, leave the reason and tell a person.
- Do not add features nobody asked for, tidy up along the way, or raise the versions of dependencies.
- Do not allocate memory, take a lock or touch files on the audio thread.

## Folders

| Place | Contents |
| --- | --- |
| `src/lib.rs`, `effect.rs`, `params.rs`, `memory.rs`, `surface.rs` | The API that products use, and programs that show parts in their own window. Compatibility is promised only here and for the use of the tool |
| `src/dsp/` | The DSP parts (`volund::dsp`). Also part of the promised API. When you change one, compare the numbers before and after in `src/tests/dsp/`, and correct the numbers in `docs/parts.md` |
| `src/runtime/`, `src/formats/` | The audio core (grid, knobs, the common frame, memory, saving) and the ways into CLAP, VST3 and AU. `src/tests/` holds their tests |
| `src/view/`, `src/window/` | The window parts and how they are drawn (no `unsafe`; the same picture on every OS), and the window of each OS. On Linux the window tests need Xvfb |
| `src/math/` | The functions for computing (`sin`, `exp`, `pow` and so on). The answer is the same to the last bit on every OS and CPU |
| `src/platform/` | The small pieces that are missing when linking without an OS development kit (added only by `volund forge`) |
| `tool/` | The `volund` command. `host/` is the host for the checks, `kit/` lists the names of OS functions and where they are, `template/` holds the templates, `explain.toml` explains the check codes, `tests/` tests the parts inside. It carries all of `src/` within it, so when you add a file there, add it to `source.rs` too |
| `tests/` | Tests that run `volund` the way people do. `temper/products/` holds samples that are broken on purpose |
| `docs/ai.md`, `docs/parts.md`, `docs/window.md`, `docs/looks.md`, `docs/blueprint.md` | The guide for AI agents that make products, the list of DSP parts, how to choose and make window parts, the names of the parts added since (written from the code), and how to write a blueprint. When you change a setting, a command, a check or a part, correct them (the `guide` tests find what disagrees) |
| `site/` | The home page, volund.seventh-well.com. `node site/build.js` writes it to `site/dist/`, and it goes online when it gets into main. `page/volund.wasm` and `page/plain.js` are built outside this repository. When the numbers in `README.md` change, change them in `page/index.html` and `page/words.js` too |

## How to check

Run what fits the change. Run everything before you push.

```bash
cargo clippy --all-targets -- -D warnings      # style
cargo test --lib                               # the audio core
cargo test --bin volund                        # the parts inside the tool
cargo test --test all                          # the commands. Narrow it down by the names below, as in `cargo test --test all forge::`
#   check, cli, code (the generated code), new, project (the settings)
#   english  whether the English and Japanese documents are in step
#   forge    building
#   temper   whether the samples broken on purpose fail with the code they aim for
#   guide    whether the examples in the guide can be made by its steps and pass the checks, and whether the samples sound the same to the last bit
```

- The `forge` tests build plugins for five other targets. Run `rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu` once beforehand. The `surface` test builds for a browser: `rustup target add wasm32-unknown-unknown`, and it runs the page with Node (on Linux only).
- If you changed the audio core, run `cargo test --lib --release` as well (it finds mistakes that appear with optimisation).
- If you changed `src/math/`, run `cargo test --release --lib every_input -- --ignored --nocapture` as well (about 30 minutes on a 4-core PC). If a fingerprint of the answers changes (`PRINTS` in `src/tests/math.rs`), the sound of some product changes. Check that ARM and Windows give the same fingerprint.
- If you changed something that exists only for another OS, run `RUSTFLAGS="--cfg volund_kit" cargo clippy --lib --bin volund --target <target> -- -D warnings` as well.
- Every `unsafe` needs its reason (`SAFETY:`); clippy stops you without it. Products and samples do not use `unsafe`.
- The official validators run too if you say where they are in `VOLUND_CLAP_VALIDATOR` and `VOLUND_VST3_VALIDATOR`.
- When you add a check, add a sample that fails it to `tests/temper/products/`.
- A PR runs everything on six GitHub machines (Windows, macOS and Linux, on x86 and ARM; `.github/workflows/check.yml`). It goes into main after all of them pass. Main does not test the same files again.
- A test that builds several products with the same id takes their folder from `Bench` in `tests/bench.rs`. Then VOLUND is compiled once and not for every product. The test fails if it is compiled again without a change.

## How to release

A person decides when. Nothing is public until step 3.

1. In one PR: `version` in `Cargo.toml`, and at the top of `CHANGELOG.md` and `CHANGELOG.ja.md` the same version with the day instead of "not released yet". The PR also makes the programs for every system and tries each of them on another machine (`.github/workflows/release.yml`).
2. After it is in main, run the workflow `release` on main. It puts the programs into a draft release.
3. A person reads the draft and presses "Publish release". This makes the tag as well.

## What must stay out

- The AAX SDK, and code copied from it
- Keys, certificates, tokens, `.env`
- Samples or test data that use the names of real people or companies
- The names of other frameworks used for comparison or reference (not in documents, code, commits or PRs)
