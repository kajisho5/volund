# 参加のしかた

[English](CONTRIBUTING.md)

不具合の報告、質問、案は、[Issue](https://github.com/kajisho5/volund/issues) に日本語か英語で書いてください。小さな直しより大きいものは、コードを書く前に Issue で相談してください。取り込めない方向に手間をかけずに済みます。

## 準備

要るのは Rust 1.91 以上だけです。VOLUND は、ほかのライブラリを使っていません。

```bash
git clone https://github.com/kajisho5/volund
cd volund
cargo test --lib
```

Linux で窓の試験を流すときは、`xvfb` も要ります。

## プルリクエストの前に

試験は、全部の OS のプラグインを作ります。初めに 1 度だけ相手を足してから、下の 2 つを流してください。

```bash
rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu wasm32-unknown-unknown
cargo clippy --all-targets -- -D warnings
cargo test
```

- その直しがなければ落ちる試験を書く。
- 動きを変えたら、`docs/spec.md` と、その日本語の訳 `docs/ja/spec.md` を同じコミットで直す。片方の言葉しか書けないときは、プルリクエストにそう書いてください。もう片方はこちらで足します。
- 音のスレッドで、メモリの確保・ロック・ファイル操作をしない。
- `cargo fmt` をかけない。標準の形とは違う書き方をしています。
- ライブラリを足さない。

決まりの全部とフォルダの地図は、[AGENTS.ja.md](AGENTS.ja.md) にあります。AI にも人にも向けたものです。つまみ・ボタン・メーターの足し方は、[docs/ja/window.md](docs/ja/window.md) に、1 個を最初から最後まで作る例つきであります。

プルリクエストは、Windows・macOS・Linux の、x86 と ARM の 6 台で試します。全部通ってから取り込みます。

## ライセンス

VOLUND は [Apache License 2.0](LICENSE) です。送ってもらったものも、同じライセンスになります。
