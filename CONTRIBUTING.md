# Contributing

[日本語](CONTRIBUTING.ja.md)

Bug reports, questions and ideas are welcome as [issues](https://github.com/kajisho5/volund/issues), in English or Japanese. For anything larger than a small fix, please open an issue before you write code, so that nobody works in a direction that cannot be merged.

## Set up

You need Rust 1.91 or later and nothing else. VOLUND uses no other libraries.

```bash
git clone https://github.com/kajisho5/volund
cd volund
cargo test --lib
```

On Linux, the window tests also need `xvfb`.

## Before you open a pull request

The tests build plugins for every OS. Add the targets once, then run both commands.

```bash
rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu wasm32-unknown-unknown
cargo clippy --all-targets -- -D warnings
cargo test
```

- Write a test that fails without your change.
- If behaviour changes, change `docs/spec.md` and its Japanese translation, `docs/ja/spec.md`, in the same commit. If you write only one of the two languages, say so in the pull request and we will add the other.
- Do not allocate memory, take a lock or touch files on the audio thread.
- Do not run `cargo fmt`. The code does not use its default style.
- Do not add libraries.

[AGENTS.md](AGENTS.md) has the full rules and a map of the folders. It is written for AI agents and people alike. To add a knob, a button or a meter, follow [docs/window.md](docs/window.md), which builds one from start to finish.

Every pull request is tested on six machines: Windows, macOS and Linux, each on x86 and ARM. All of them have to pass.

## License

VOLUND is under the [Apache License 2.0](LICENSE). What you contribute comes under the same license.
