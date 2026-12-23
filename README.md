# VOLUND

オーディオプラグインを「作る → 検査する → 署名する → 配る」まで、1 つの道具でつなぐ C++17 のフレームワーク。
1 つのコードから CLAP・VST3・AU・AAX を作る。人が作るときも、AI が作るときも、同じ道具で確かめられる。

*A C++17 framework to build, test, sign and ship audio plug-ins — for people and for AI agents. Early stage: effects without a window build as CLAP and VST3 and pass both official validators on Linux. Windows and macOS are not tested yet.*

**作っている途中。** 製品に使うのは、まだ早い。

| | |
| --- | --- |
| できること | 音を受けて音を返すエフェクトを CLAP と VST3 にする。Linux で、両方の公式検査に合格 |
| | できたものを 31 項目で検査する（ブロックの長さ、サンプルレート、保存、音声スレッドの安全など） |
| | 重い製品では、同じ所の 2 回目の再生から計算しない |
| まだのこと | 画面、AAX、MIDI、署名と配布。Windows と macOS で動かして確かめること |

## 始め方

Python 3.11 以上、CMake 3.21 以上、ninja、C++17 のコンパイラが要る。

```bash
git clone https://github.com/kajisho5/volund
export PATH="$PWD/volund/bin:$PATH"

volund new first-blade    # ひな形を作る。中身は、動く歪みのエフェクト
cd first-blade
volund forge              # ビルドする。build/ に .clap と .vst3 ができる
volund temper --quick     # 検査する
```

直す所は、製品の情報とつまみを書く `volund.toml` と、音の処理を書く `src/first_blade.cpp` の 2 つ。

## 文書

- [AI 用の説明書](docs/ai.md)：これ 1 つで製品を作れる。AI に渡すときも、人が読むときも、ここから
- [設計書](docs/design.md)：何を、なぜ、どの順で作るか
- [仕様書](docs/spec.md)：どう動くか

## ライセンス

[Apache License 2.0](LICENSE)。VOLUND の名前の使用は、このライセンスに含まれない。使っている部品は [third_party](third_party/README.md)。

AAX の SDK はこのリポジトリに含まれない。使う人が Avid から受け取る。
