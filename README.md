# VOLUND

**オーディオプラグインを作って検査する、Rust のフレームワーク。**
音の処理を 1 回書けば、CLAP・VST3・AU のプラグインになる。Windows・macOS・Linux 用を、1 台の PC から作れて、どこで鳴らしても 1 ビットも違わない音になる。正しく動くかは、コマンド 1 つで確かめられる。人が作っても AI が作っても、使う道具は同じ。

*A Rust framework for building and testing audio plug-ins. Write the DSP once, get CLAP and VST3 for Windows, macOS and Linux from a single machine with nothing but Rust, with bit-identical sound on every one of them, and check the result with one command, whether a person or an AI agent wrote it. Early stage: effects without a window. Tested on Linux; not yet on real Windows or macOS.*

> **作っている途中。** 製品に使うのは、まだ早い。

名前は、名剣を打つ伝説の鍛冶師から取った。`forge`（鍛える）で作り、`temper`（焼きを入れる）で検査する。

## これでプラグインが 1 つできる

音量を変えるプラグインなら、音の処理はこれで全部。

```rust
use volund::prelude::*;

volund::params!(); // volund.toml から作られる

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

つまみは、製品の名前などと一緒に `volund.toml` に書く。

```toml
[[param]]
id      = "gain"
name    = "Gain"
help    = "音量。0 dB なら、入った音がそのまま出る"
unit    = "dB"
min     = -60.0
max     = 12.0
default = 0.0
```

DAW とのやりとり、つまみの動きのなめらかさ、設定の保存と読み込み、バイパスは VOLUND が受け持つ。製品のコードに `unsafe` は要らない。音の計算が途中で止まっても（Rust の panic）、そのプラグインが無音になるだけで、DAW は落ちない。
このプラグインの全体は [examples/plain-gain](examples/plain-gain) にある。

## 始め方

[Rust](https://rustup.rs) 1.91 以上が要る。全部を Rust で書いていて、ほかの人のライブラリは使っていない。

```bash
cargo install --git https://github.com/kajisho5/volund

volund new first-blade    # ひな形を作る。中身は、動く歪みのエフェクト
cd first-blade
volund forge              # ビルドする。build/ に .clap と .vst3 ができる
volund temper --quick     # 検査する
```

ほかの OS 用も、同じ PC で作れる。Mac も Visual Studio も要らない。足りない Rust の部品があれば、入れるコマンドが出る。

```bash
volund forge --target all              # Windows・macOS・Linux 用を、build/windows/ のように分けて置く
volund forge --target windows macos    # 選んで作る
```

直す所は、製品の情報とつまみを書く `volund.toml` と、音の処理を書く `src/lib.rs` の 2 つ。ふつうの Rust のプロジェクトなので、`cargo` もエディターの補完も、そのまま使える。

| コマンド | すること |
| --- | --- |
| `volund new` | ひな形を作る |
| `volund check` | 設定とつまみの番号を、数秒で確かめる |
| `volund forge` | CLAP・VST3・AU（Mac 用）をビルドする。`--target` で、ほかの OS 用も |
| `volund temper` | できたプラグインを 33 項目で検査する。`clap-validator` と `vst3-validator` があれば、一緒に流す |
| `volund explain` | 検査の番号から、原因と直し方を出す |

## 目指すことと、今

| 目指すこと | 今 |
| --- | --- |
| 1 つのコードから CLAP・VST3・AU・AAX を作る | CLAP・VST3・AU はできた（AU は、まだ Mac で動かしていない）。AAX はこれから |
| Windows・macOS・Linux 用を、1 台の PC から作る | Linux の PC で作れた。本物の Windows と macOS で動かすのはこれから |
| DAW が音を区切る長さが違っても、同じ音になる | できた |
| OS と CPU が違っても、1 ビットも違わない音になる | できた。Linux（x64 と ARM）と Windows（x64）用で確かめた。macOS はこれから |
| バージョンを上げても、前に作った曲の音が変わらない | できた。変わったら検査で止まり、わざとなら人が認める |
| 重い処理は、同じ所を 2 回目に再生するときに計算しない | メモリに覚える分はできた。SSD に置く分はこれから |
| AI が、自分で作って自分で確かめられる | 説明書と検査はできた。音と画面を AI に見せる道具はこれから |
| 録音するときは、スイッチ 1 つで追加の遅延をなくす | これから |
| 画面を開いても、メモリをあまり使わない | これから（今は、DAW の標準の画面で動かす） |
| 知らない作者のプラグインでも、中身を自分で確かめられる | 設計だけ |
| 署名、配布、更新までコマンドで済ませる | これから |

確かめたのは Linux（Ubuntu 24.04）。見本は、CLAP と VST3 の公式の検査に合格し、DAW の Ardour でも音が出た。Windows 用は、Wine の上で VOLUND の検査に通った。本物の Windows と macOS では、まだ動かしていない。Mac 用の AU は、macOS の代わりをする部品を相手にした試験だけに通っている。

## 文書

- [AI 用の説明書](docs/ai.md)：これ 1 つで製品を作れる。AI に渡すときも、人が読むときも、ここから
- [設計書](docs/design.md)：何を、なぜ、どの順で作るか
- [仕様書](docs/spec.md)：どう動くか

## ライセンス

[Apache License 2.0](LICENSE)。VOLUND の名前の使用は、このライセンスに含まれない。CLAP と VST3 の口の定義は、公式のヘッダーを写した（[third_party](third_party/README.md)）。

AAX の SDK はこのリポジトリに含まれない。使う人が Avid から受け取る。
