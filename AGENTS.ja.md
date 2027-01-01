# AGENTS.md — VOLUND

オーディオプラグイン用のフレームワーク。全部を Rust（1.91 以上）で書き、ほかの人のライブラリは使わない。

[English](AGENTS.md)

## 正

| 何 | どこ |
| --- | --- |
| 目的、決定と理由、作る順番、終わりの条件 | `docs/design.md` |
| 動き、形式、API、検査項目、上限 | `docs/spec.md` |

- 食い違ったら、実装を止めて文書を先に直す。動きを変えたら、同じコミットで `docs/spec.md` も直す。
- 英語が先：文書、図、表示、覚え書き、試験の名前。日本語の訳は `docs/ja/` と、名前の終わりが `.ja.md` のファイルにある。同じコミットで直す（`english` の試験が、ずれを見つける）。
- 仕組みを足す・変えるときは、設計書に、日英の両方で図を必ず付ける。図は `src/tests/figure.rs` に書き、`VOLUND_FIGURES=write cargo test --lib figures_` で書き出す。図だけで流れが分かるようにし、同じ流れを `alt` にも文で書く。
- スレッドをまたぐ変数（`src/runtime/atom.rs` のもの）を足す・変えるときは、`src/tests/order.rs` に手順を書き、本物のコードと比べる。
- 様子が変わるもの（鍵、休み、ボタンなど）を足す・変えるときは、「今の様子 × 起こること」の全部のマスを `const fn` の表に書き、本物のコードと図の両方がその表を引くようにする（手本は `src/runtime/keys.rs` の `next()`）。`_` で残りをまとめない。全部の順番を本物に通す試験を付け、わざと間違えて、見つかることを確かめる。
- 不具合を見つけたら、コードより先に設計図を直す。無かったマスを探し、様子か出来事を足し、落ちる試験を書いてから、コードを直す（設計書 12.1）。
- 次に作るのは、`docs/ja/design.md` 19.1 の表で、まだ終わっていない一番上の行。上の行に進められる仕事がある間は、下の行を始めない。
- 速さに関わる変更は、前と後を同じ条件で測る。既存のフレームワークに負けたら、直すか、理由を報告する（設計書の G14）。1 ブロックの命令の数には予算がある（`cargo test --profile weight --lib weight_ -- --ignored`、設計書の 7.8）。上げるときは、理由を PR に書く。

## 決まり

- 短く、ふつうの言葉で書く。日本語の文では、「版」ではなく「バージョン」と書く。
- 事実・推測・未確認を分けて書く。測っていない数値を、測ったように書かない。
- 検査の基準をゆるめて通さない。ゆるめるときは理由を残し、人に知らせる。
- 頼まれていない機能、ついでの整理、依存のバージョン上げをしない。
- 音声スレッドで、メモリの確保・ロック・ファイル操作をしない。

## フォルダ

| 場所 | 中身 |
| --- | --- |
| `src/lib.rs`・`effect.rs`・`params.rs`・`memory.rs`・`surface.rs` | 製品と、自分の窓に部品を出すプログラムが使う API。互換を約束するのは、ここと道具の使い方だけ |
| `src/dsp/` | 音の部品（`volund::dsp`）。これも約束する API。1 つ直したら、`src/tests/dsp/` で前と後の数字を比べ、`docs/parts.md` の数字も直す |
| `src/runtime/`・`src/formats/` | 音の土台（格子、つまみ、共通の枠、記憶、保存）と、CLAP・VST3・AU の口。`src/tests/` は、その試験 |
| `src/view/`・`src/window/` | 画面の部品と描き方（`unsafe` なし。どの OS でも同じ絵）と、OS ごとの窓。窓の試験は、Linux では Xvfb が要る |
| `src/math/` | 計算の関数（`sin`・`exp`・`pow` など）。どの OS・CPU でも、1 ビットも違わない答えになる |
| `src/platform/` | OS の開発キットなしでつなぐときに足りない、小さな部品（`volund forge` のときだけ入る） |
| `tool/` | `volund` コマンド。`host/` は検査のホスト、`kit/` は OS の関数の名前と置き場所の一覧、`template/` はひな形、`explain.toml` は検査番号の説明、`tests/` は中の部品の試験。`src/` を丸ごと中に持つので、ファイルを足したら `source.rs` にも足す |
| `tests/` | `volund` を、使う人と同じように動かす試験。`temper/products/` は、わざと壊した見本 |
| `docs/ai.md`・`docs/parts.md`・`docs/window.md`・`docs/looks.md`・`docs/blueprint.md` | 製品を作る AI 用の説明書、音の部品の一覧、窓の部品の選び方と作り方、増やした部品の名前（コードから書く）、設計図の書き方。項目・コマンド・検査・部品を変えたら直す（`guide` の試験が食い違いを見つける） |
| `site/` | ホームページ（volund.seventh-well.com）。`node site/build.js` が `site/dist/` に書き出し、main に入ると公開される。`page/volund.wasm` と `page/plain.js` は、このリポの外で組み立てている。`README.md` の数字が変わったら、`page/index.html` と `page/words.js` の数字も直す |

## 確かめ方

変えた所に合わせて流す。push の前には全部流す。

```bash
cargo clippy --all-targets -- -D warnings      # 書き方
cargo test --lib                               # 音の土台
cargo test --bin volund                        # 道具の中の部品
cargo test --test all                          # コマンド。`cargo test --test all forge::` のように、下の名前で絞れる
#   check、cli、code（作るコード）、new、project（設定）
#   english  英語と日本語の文書がずれていないか
#   forge    ビルド
#   temper   わざと壊した見本が、狙った番号で落ちるか
#   guide    説明書の例と見本が、手順のとおりに作れて、検査に通るか。見本の音が、前と 1 ビットも違わないか
```

- `forge` の試験は、5 つの相手のプラグインを全部作る。先に 1 度だけ `rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu` を流す。`surface` の試験は、ブラウザ用にも作る：`rustup target add wasm32-unknown-unknown`。ページは Node で動かす（Linux だけ）。
- 音の土台を変えたら、`cargo test --lib --release` も流す（最適化で変わる間違いを見つける）。
- `src/math/` を変えたら、`cargo test --release --lib every_input -- --ignored --nocapture` も流す（4 コアの PC で 30 分ほど）。答えの指紋（`src/tests/math.rs` の `PRINTS`）が変わるのは、どこかの製品の音が変わるということ。ARM と Windows でも同じ指紋になるか確かめる。
- ほかの OS だけの所を変えたら、`RUSTFLAGS="--cfg volund_kit" cargo clippy --lib --bin volund --target <相手> -- -D warnings` も流す。
- `unsafe` には、正しい理由（`SAFETY:`）を必ず書く。書かないと clippy が止める。製品のコードと見本では使わない。
- 公式の検査は、`VOLUND_CLAP_VALIDATOR`・`VOLUND_VST3_VALIDATOR` で場所を教えると、一緒に動く。
- 検査を足したら、それで落ちる見本を `tests/temper/products/` に足す。
- PR を出すと、GitHub の PC 6 台（Windows・macOS・Linux の、x86 と ARM）で全部流れる（`.github/workflows/check.yml`）。全部通ってから main に入れる。main では、同じ中身をもう一度は試験しない。
- 同じ ID の製品をいくつもビルドする試験は、`tests/bench.rs` の `Bench` からフォルダを借りる。こうすると、VOLUND のコンパイルは製品ごとではなく 1 回で済む。変更がないのにコンパイルし直すと、試験が落ちる。

## 公開のしかた

いつ出すかは人が決める。3 番までは、何も公開されない。

1. 1 つの PR で、`Cargo.toml` の `version` と、`CHANGELOG.md`・`CHANGELOG.ja.md` のいちばん上を同じバージョンにし、「まだ公開していない」を日付に変える。この PR では、全部の OS 用のプログラムを作り、それぞれ別のマシンで試すところまで流れる（`.github/workflows/release.yml`）。
2. main に入れたあと、main で `release` のワークフローを動かす。プログラムが、公開の下書きに入る。
3. 人が下書きを読んで「Publish release」を押す。このときタグもできる。

## 入れてはいけないもの

- AAX の SDK と、そこから写したコード
- 鍵、証明書、トークン、`.env`
- 実在の人・会社の名前を使った見本やテストデータ
- 比較や参考にした、ほかのフレームワークの名前（文書・コード・コミット・PR のどこにも書かない）
