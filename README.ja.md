# VOLUND

[English](README.md)

**オーディオプラグインを作って検査する、Rust のフレームワーク。**
音の処理を 1 回書けば、CLAP・VST3・AU のプラグインになる。Windows・macOS・Linux 用を、1 台の PC から作れて、どこで鳴らしても 1 ビットも違わない音になる。正しく動くかは、コマンド 1 つで確かめられる。人が作っても AI が作っても、使う道具は同じ。

> **作っている途中。** 製品に使うのは、まだ早い。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/first-blade-dark.png">
  <img src="docs/images/first-blade-light.png" width="532" alt="見本のプラグイン First Blade の窓。いちばん上に音色の名前、Drive・Tone・Mix・Output のつまみと、Soft と Hard の選択">
</picture>

見本の [First Blade](examples/first-blade) の窓。製品に画面のコードは 1 行もなく、つまみの一覧から VOLUND が作る。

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
手元の SoundFont で GM の全 128 音色と打楽器を鳴らすには [examples/gm](examples/gm/README.ja.md) を参照。

## 始め方

[Rust](https://rustup.rs) 1.91 以上が要る。全部を Rust で書いていて、ほかの人のライブラリは使っていない。

```bash
cargo install --git https://github.com/kajisho5/volund

volund new first-blade --lang ja    # ひな形を作る。中身は、動く歪みのエフェクト
cd first-blade
volund forge --install    # ビルドして、DAW が探す場所に置く
volund temper --quick     # 検査する
```

DAW でプラグインを探し直すと、一覧に First Blade が出てくる。同じファイルは `build/` にもある。`volund forge --uninstall` で取り除ける。

コマンドの表示は英語。どのコマンドも、`--lang ja` を付けると日本語になる。`volund new` に付けると、ひな形の説明の文も日本語になる。

ほかの OS 用も、同じ PC で作れる。Mac も Visual Studio も要らない。足りないものがあれば、`volund doctor` が、入れるコマンドを出す。

```bash
volund forge --target all              # Windows・macOS・Linux 用を、build/windows/ のように分けて置く
volund forge --target windows macos    # 選んで作る
```

直す所は、製品の情報とつまみを書く `volund.toml` と、音の処理を書く `src/lib.rs` の 2 つ。ふつうの Rust のプロジェクトなので、`cargo` もエディターの補完も、そのまま使える。

音の処理は、C・C++・Zig でも書ける。`volund new first-blade --core cpp` で、`src/core.cpp` のあるひな形ができる。ほかは何も変わらず、音も同じ。用意してある音の部品も、同じように使える。

| コマンド | すること |
| --- | --- |
| `volund new` | ひな形を作る。`--template` で、EQ・コンプ・リバーブ・ディレイ・シンセ・サンプラー・ドラム・アルペジエーターなど 20 種類から選べる。`--core` で、音の処理を書く言語を選べる |
| `volund check` | 設定とつまみの番号を、数秒で確かめる |
| `volund forge` | CLAP・VST3・AU（Mac 用）をビルドする。`--install` で、DAW が探す場所に置く。`--target` で、ほかの OS 用も。`--format app` で、DAW なしで動くプログラムも作れる |
| `volund temper` | できたプラグインを 37 項目で検査する。`clap-validator` と `vst3-validator` があれば一緒に流し、macOS では `auval` も流す |
| `volund listen` | 試験の音をプラグインに通し、大きさ・歪み・周波数特性・折り返し雑音・遅延・アタックとリリースを、数字と絵で返す。`--compare` で、前のビルドと違う所も。`--file` は、できあがった音を測る。プチッ・音切れ・振り切れの正確な場所が分かる |
| `volund library` | 音の部品を、C・C++・Python・Swift など、C を呼べる言語のプログラムから使えるライブラリにする。音は 1 ビットも違わない |
| `volund explain` | 検査の番号から、原因と直し方を出す |
| `volund docs` | 道具と同じバージョンの説明書を、章か言葉で引く |
| `volund doctor` | この PC に足りないものを、入れるコマンドと一緒に知らせる |

## 目指すことと、今

| 目指すこと | 今 |
| --- | --- |
| 1 つのコードから CLAP・VST3・AU・AAX を作る | CLAP・VST3・AU はできた（AU は、Apple の検査 `auval` に合格する。DAW ではまだ試していない）。AAX はこれから |
| Windows・macOS・Linux 用を、1 台の PC から作る | Linux の PC で作れた。Windows と macOS の PC では、その OS 用を作れた。そこからほかの OS 用を作るのは、まだ試していない |
| DAW が音を区切る長さが違っても、同じ音になる | できた |
| OS と CPU が違っても、1 ビットも違わない音になる | できた。Windows・macOS・Linux の、x86 と ARM の両方で確かめた |
| バージョンを上げても、前に作った曲の音が変わらない | できた。変わったら検査で止まり、わざとなら人が認める |
| フィルターや残響を、いちから書かなくてよい | 音の部品が 36 個できた（フィルター、歪み、コンプレッサー、残響、畳み込み、直線位相の EQ、こだま、揺れ、測定、シンセの声など） |
| 重い処理は、同じ所を 2 回目に再生するときに計算しない | メモリに覚える分はできた。SSD に置く分はこれから |
| AI が、自分で作って自分で確かめられる | 説明書と検査と、画面を絵にする `volund look` はできた。プラグインの音がどうなっているかと、できあがった音に何があるかは、`volund listen` が数字で知らせる。AI アプリとつなぐ所はこれから |
| 音色に名前を付けて保存し、どの DAW でも呼び出せる | できた。窓に一覧があり、製品に音色を付けておくこともできる。Linux の DAW 1 つで確かめた |
| 録音するときは、スイッチ 1 つで追加の遅延をなくす | これから |
| 画面を開いても、メモリをあまり使わない | 自動で並ぶ窓と、`volund.toml` で組み立てる窓はできた。自分の部品も Rust で描ける（Linux の Ardour で開いて動いた。Windows と macOS の DAW ではまだ試していない）。メモリの量は、まだ測っていない |
| 知らない作者のプラグインでも、中身を自分で確かめられる | 設計だけ |
| 署名、配布、更新までコマンドで済ませる | これから |

直すたびに、GitHub の PC 6 台（Windows・macOS・Linux の、x86 と ARM）で試している。どの PC でも、見本をその場で作れて、VOLUND の検査と、CLAP と VST3 の公式の検査に合格し、音は Linux で録っておいたものと 1 ビットも違わない。DAW で音を出したのは、Linux の Ardour だけ。Mac 用の AU は、macOS の代わりをする部品を相手にした試験だけに通っている。

## 文書

- [AI 用の説明書](docs/ja/ai.md)：これ 1 つで製品を作れる。AI に渡すときも、人が読むときも、ここから
- [音の部品](docs/ja/parts.md)：フィルターや残響などの一覧と使い方、確かめた数字
- [窓の部品](docs/ja/window.md)：つまみ・ボタン・メーター・グラフの選び方と、新しい部品の作り方
- [設計図の書き方](docs/ja/blueprint.md)：自分の製品のコードを書く前に、何を決めるか。抜けのない表と、その全部をたどる試験の書き方
- [設計書](docs/ja/design.md)：何を、なぜ、どの順で作るか
- [仕様書](docs/ja/spec.md)：どう動くか
- [参加のしかた](CONTRIBUTING.ja.md)：不具合の報告、案、コードの送り方。安全にかかわる問題は [Security](SECURITY.md)

## ライセンス

[Apache License 2.0](LICENSE)。VOLUND の名前の使用は、このライセンスに含まれない。CLAP と VST3 の口の定義は、公式のヘッダーを写した（[third_party](third_party/README.md)）。

AAX の SDK はこのリポジトリに含まれない。使う人が Avid から受け取る。
