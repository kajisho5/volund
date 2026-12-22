# VOLUND 仕様書

状態：**承認済み**（2026-12-22）　対象：最初の公開（0.x）まで
なぜそう決めたかは [設計書](design.md) に書く。ここには「どう動くか」だけを書く。数値は、出どころを書いたもの以外は設計値で、作りながら測って見直す。

## 1. 用語

| 言葉 | 意味 |
| --- | --- |
| 製品 | VOLUND で作るプラグイン 1 つ |
| 格子 | 音の先頭から数えた 32 サンプルごとの区切り |
| 共通の枠 | Mix・Output・Bypass など、VOLUND が受け持つ処理 |
| 番号 | ホストに渡すパラメータの番号。`volund.lock` が決める |
| 値 | 人が読む単位の数（dB、Hz など） |
| ホスト値 | ホストに渡す数。連続なら 0〜1、段階なら 0 からの順番 |
| 鞘、中身 | 差し替えと隔離に使う外側のプラグインと、本体（18 章） |

## 2. 製品のフォルダ

`volund new first-blade` が作るもの：

```text
first-blade/
  volund.toml        製品の情報。人（と AI）が書く
  volund.lock        番号の記録。道具が書く。必ずコミットする
  CMakeLists.txt     IDE で開くとき用
  src/first_blade.cpp
  ui/index.html      なくてもよい。なければ標準の画面になる
  tests/states/      公開したバージョンごとの保存データ
  tests/golden/      公開したバージョンごとの音の記録
  AGENTS.md          AI 用の決まりとコマンド
  CLAUDE.md          「@AGENTS.md」の 1 行
  .gitignore
```

## 3. volund.toml

### 3.1 例

```toml
#:schema https://raw.githubusercontent.com/kajisho5/volund/main/schema/volund.schema.json

[plugin]
id       = "com.example.first-blade"
name     = "First Blade"
version  = "0.1.0"
class    = "FirstBlade"
summary  = "入力を持ち上げて歪ませ、高い音を丸める"
features = ["distortion"]

[maker]
name = "Example Audio"
code = "Exmp"
url  = "https://example.com"

[formats]
build = ["clap", "vst3", "au", "aax"]

[audio]
layouts   = ["mono", "stereo"]
sidechain = false

[frame]
mix    = true
output = true

[[param]]
id      = "drive"
name    = "Drive"
help    = "歪みの量。上げるほど倍音が増え、音が前に出る"
unit    = "dB"
min     = 0.0
max     = 24.0
default = 6.0

[[param]]
id      = "tone"
name    = "Tone"
help    = "高い音の丸め方。下げるほど暗く、耳に痛くない音になる"
unit    = "Hz"
min     = 500.0
max     = 20000.0
default = 12000.0
curve   = "log"

[[param]]
id      = "shape"
name    = "Shape"
help    = "歪み方。Soft はなだらか、Hard は角が立つ"
steps   = ["Soft", "Hard"]
default = "Soft"

[[page]]
name   = "Main"
params = ["drive", "tone", "shape", "volund.mix", "volund.output"]

[ui]
size = [560, 320]
```

### 3.2 項目

知らない項目があればエラーにする（書き間違いを見逃さないため）。

| 項目 | 必須 | 既定 | 決まり |
| --- | --- | --- | --- |
| `plugin.id` | ○ | | 逆ドメイン。小文字・数字・`-`・`.`、128 文字まで。公開後は変えない |
| `plugin.name` | ○ | | 1〜64 文字 |
| `plugin.version` | ○ | | `1.2.3` の形 |
| `plugin.class` | ○ | | C++ のクラス名 |
| `plugin.kind` | | `effect` | 今は `effect` だけ |
| `plugin.summary` | ○ | | 1 文、200 文字まで |
| `plugin.features` | ○ | | CLAP の分類を 1 つ以上。ほかの形式の分類はここから決める |
| `maker.name` | ○ | | 1〜64 文字 |
| `maker.code` | ○ | | 英数字 4 文字、大文字を 1 つ以上。AU と AAX で使う |
| `maker.url` | | | `https://` で始まる |
| `formats.build` | | `clap`・`vst3`・`au` | `aax` を足すと AAX も作る。その OS で作れない形式は理由を出して飛ばす |
| `audio.layouts` | | `mono`・`stereo` | 入力と出力は同じ数 |
| `audio.sidechain` | | `false` | `true` で 2 つ目の入力を付ける |
| `audio.midi_in` | | `false` | `true` で MIDI を受け取る |
| `audio.live` | | `process` | 録音スイッチを入れたときの動き。`process` は遅延 0 で処理する。`bypass` は素通し（8.2） |
| `audio.replay` | | `true` | `false` で、記憶を使わない（8.3） |
| `frame.mix` など | | `false` | 8 章。Bypass は必ず付く |
| `param.id` | ○ | | 小文字・数字・`_`・`.`、64 文字まで。公開後は変えない |
| `param.name`・`param.help` | ○ | | 名前は 32 文字、説明は 200 文字まで |
| `param.min`・`max`・`default` | 連続なら ○ | | 有限の数。`min < max`、既定値は範囲の中 |
| `param.steps` | 段階なら ○ | | 2〜128 個。名前が重ならない |
| `param.curve`・`k` | | `lin` | 5.1 |
| `param.unit` | | なし | 表示に使う |
| `param.min_label`・`max_label` | | なし | 端の表示（`Off`、`∞` など） |
| `param.short` | | 自動 | 操作卓の短い表示。長い順に並べる |
| `param.smooth_ms` | | `20` | 0〜1000 |
| `param.automate` | | `true` | `false` は、試し聴きなどの監視用 |
| `param.restart` | | `false` | 遅延が変わる設定に付ける（7.3） |
| `page` | | 自動 | 1 ページ 8 個まで |
| `readout` | | なし | 音の処理が測った値。`id`・`name`・`unit`・`kind`（`value` か `gain-reduction`） |
| `action` | | なし | 画面のボタン。`id`・`name`・`help`・`thread`（`audio` か `main`） |
| `ui.size` | | 自動 | 幅と高さ。200〜4000 |
| `ui.engine` | | `auto` | `light` は軽い窓、`web` は WebView。`auto` は自動で選ぶ（11.4） |
| `ui.zoom` | | `[75, 200]` | 拡大率の下限と上限（%） |
| `temper.allow` | | なし | 検査の基準をゆるめる。`check`・`value`・`reason` が必須 |
| `ai.connect` | | `true` | `false` で、利用者の AI とのつなぎ口を外す（17.3） |
| `sign`・`ship`・`license` | | なし | 19 章、20 章 |

## 4. volund.lock

道具が作り、人は直さない。コミットしないと `check` が止める。

```toml
format = 1

[ids]
vst3        = "8f1c2ad09b7e4c55a3d0e6b1f4720c9e"
au_type     = "aufx"
au_subtype  = "FiBl"
aax_product = "FiBl"

[ids.aax_native]
mono   = "FiB1"
stereo = "FiB2"

[[param]]
n     = 1
id    = "volund.bypass"
kind  = "step"
count = 2

[[param]]
n     = 4
id    = "drive"
kind  = "range"
min   = 0.0
max   = 24.0
curve = "lin"
```

- `n` は初めて現れた順に 1 から振る。最初は「Bypass、枠で選んだもの、製品のパラメータ」の順。
- 製品から消したパラメータは `retired = true` にして残す。番号は使い回さない。
- 公開したあとに `kind`・`min`・`max`・`curve`・`count` を変えると、`check` が C03 で止める。段階は末尾に足すときだけ認める。
- どうしても変えるときは `volund check --break`。対話できる端末で、製品名を打ち込んだときだけ通る。

## 5. パラメータ

### 5.1 曲線

x はホスト値（0〜1）、v は値。

| 名前 | 式 | 条件 |
| --- | --- | --- |
| `lin` | v = min + x (max − min) | |
| `log` | v = min (max / min)^x | min > 0 |
| `skew` | v = min + (max − min) x^k | k > 0 |
| `symlog` | u = 2x − 1、v = sign(u) · max · ((1 + K)^\|u\| − 1) / K | min = −max。K の既定は 2000 |
| `fader` | x = 0 は Off。0 のすぐ右が −100 dB、x が 0.25・0.5・0.75・1 のとき −50・−20・0・+10 dB。間は直線 | dB だけ |

### 5.2 値の扱い

- 有限でない数を受け取ったら既定値、範囲の外なら端の値にする。
- 値を文字にし、その文字を値に戻したとき、表示が同じになる（検査 P06）。
- 小数点は、OS の言語に関係なく「.」。

### 5.3 共通のパラメータ

| ID | 範囲 | 既定 | 付く条件 |
| --- | --- | --- | --- |
| `volund.bypass` | Off・On | Off | 必ず |
| `volund.mix` | 0〜100 % | 100 | `frame.mix` |
| `volund.output` | −24〜+24 dB | 0 | `frame.output` |
| `volund.autogain` | Off・On | Off | `frame.autogain` |
| `volund.delta` | Off・On | Off | `frame.delta` |

## 6. C++ の API

### 6.1 見本（音の処理の全部）

```cpp
#include "volund.gen.hpp"   // volund.toml から作られる
#include <algorithm>
#include <cmath>

// 入力を持ち上げて歪ませ、高い音を丸める。Mix・Output・Bypass は共通の枠が受け持つ。
class FirstBlade final : public volund::Effect<Params> {
    float a_ = 1.0f, z_[2] = {};

    void reset() override { z_[0] = z_[1] = 0.0f; }

    void control() override {   // 32 サンプルごとに 1 回。係数の計算はここ
        a_ = 1.0f - std::exp(-6.2831853f * p.tone.now() / rate());
    }

    void process(volund::Block& b) override {
        const bool hard = p.shape == Shape::Hard;
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) {
                const float x = b.in[c][i] * volund::gain(p.drive[i]);
                const float y = hard ? std::clamp(x, -1.0f, 1.0f) : std::tanh(x);
                z_[c] += a_ * (y - z_[c]);
                b.out[c][i] = z_[c];
            }
    }
};

VOLUND_PLUGIN(FirstBlade)
```

### 6.2 道具が作るヘッダー

`volund.gen.hpp` に、パラメータの型を作る。人は直さない。

```cpp
enum class Shape { Soft, Hard };

struct Params : volund::detail::ParamSetOf<3> {
    volund::Level drive{*this, 0};   // 製品のパラメータの中で何番目か。番号（volund.lock の n）ではない
    volund::Range tone{*this, 1};
    volund::Choice<Shape> shape{*this, 2};
};
```

単位が dB のものは `Level`、それ以外の連続する値は `Range`、段階のあるものは `Choice` になる。このあとに、番号・範囲・名前などの表が続く。

| 書き方 | 返すもの |
| --- | --- |
| `p.drive[i]` | この区切りの i 番目の値。なめらかにつないだ途中の値。`i` は 0 から `frames - 1` まで |
| `p.drive.gain(i)` | 同じ値をゲインに直したもの。`volund::gain(p.drive[i])` より速い。`unit = "dB"` のパラメータだけにある（ほかで使うとコンパイルエラー） |
| `p.tone.now()` | この格子の頭での値（途中の値） |
| `p.tone.target()` | つまみが指している値 |
| `p.shape == Shape::Hard` | 段階の比較。格子の途中では変わらない |
| `p.drive.changed()` | 前の `control()` から変わったか |
| `p.drive.write(v)` | 製品が自分で値を決め、ホストに記録させる（学習ボタンなど） |

ほかに、製品の中で使えるもの：

| 書き方 | 返すもの |
| --- | --- |
| `rate()` | サンプルレート（`float`） |
| `transport()` | 曲の速さと位置。格子の頭での値。ホストが教えないものは 0（拍子は 4/4） |
| `volund::gain(dB)` | dB をゲインにする。−120〜+60 dB で誤差は 1/100 万未満（実測） |

### 6.3 製品が書く関数

`process()` だけが必須。

| 関数 | 呼ばれるとき | スレッド |
| --- | --- | --- |
| `prepare(const Setup&)` | 音が始まる前。サンプルレートなどが決まったとき。音の記憶の置き場もここで受け取る。このあと、必ず `reset()` が呼ばれる | メイン |
| `reset()` | `prepare()` のあと、止めたとき、飛んだとき、休み（7.4）から戻るとき。音の記憶を全部消し、新しく作ったときと同じにする | 音声。`prepare()` のあとはメイン |
| `control()` | 格子の頭で 1 回 | 音声 |
| `process(Block&)` | 格子の中を 1 回以上。`frames` は 1〜32 | 音声 |
| `latency()` | `prepare()` のあと。サンプル数を返す | メイン |
| `tail()` | 入力が止まってから 80 dB 下がるまでの秒数を返す。既定は 0.1。ずっと続くなら、とても大きい数か ∞ | 音声。`prepare()` のあとはメイン |
| `memory()` | 何秒前までの音が、今の音に影響するか（−120 dB まで）。既定は `tail()` の 1.5 倍 | 音声 |
| `midi(const Midi&)` | `audio.midi_in` のとき。届いた位置で区切って呼ぶ | 音声 |
| `action(Action, std::string_view)` | 画面のボタン | `thread` の指定どおり |

`Setup` の中身：

| 名前 | 意味 |
| --- | --- |
| `rate`・`channels` | サンプルレートとチャンネル数 |
| `offline` | 書き出し中か |
| `live` | 録音スイッチが入っているか。`true` のとき、`latency()` は 0 を返す |
| `buffer<T>(n)` | 音の記憶の置き場。0 で始まる。触るまでメモリを使わない |

`Block` の中身：`frames`、`channels`、`in`、`out`、`side`（サイドチェーン。つながっていなければ `nullptr`）。`out` は、`in` とも `side` とも必ず別の場所。

### 6.4 スレッドの決まり

- 音声スレッドの関数では、メモリの確保・解放、ロック、ファイル、文字の出力をしない。検査 R01・R02 が見る。
- `prepare()` は音声スレッドの関数と同時には呼ばれない。
- 音の記憶は、`buffer` で受け取った場所か、クラスの中の数と配列に置く。`std::vector` や `std::string` には置かない（丸ごと写して戻せないため）。検査 S16 が見る。
- 保存と読み込みは、音を止めずにメインスレッドで行う。だから、音の処理が持つデータは次の部品で受け渡す。

### 6.5 受け渡しの部品

| 部品 | 使いどころ |
| --- | --- |
| `volund::Saved<T>` | 製品と一緒に保存したい小さな値。音声スレッドが書き、保存は壊れていない写しを読む |
| `volund::Handoff<T>` | 読み込んだ IR や学習済みモデルのような大きなもの。メインから音声へ渡し、古いものはメインで捨てる |
| `volund::Job<In, Out>` | 重い計算を裏で行う。書き出し中は終わるまで待つので、結果が毎回同じになる |
| `volund::Random` | 乱数。始まりから数えた位置で決まるので、同じ所ではいつも同じ値になる |
| `r.<id> = 値` | `[[readout]]` の値を画面とホストへ送る |

`Saved`・`Handoff`・`Job` の中身が変わると番号が 1 つ増え、記憶の指紋（8.3）に入る。

## 7. 処理の順番

### 7.1 1 ブロックの流れ

1. 入力の NaN と ∞ を 0 にする。
2. つまみの変化を受け取る。その時刻以降の、最初の格子で効かせる。
3. 記憶に同じものがあれば、4〜6 の代わりにそれを返す（8.3）。
4. 格子の頭なら `control()` を呼ぶ。
5. 格子かブロックの終わりまで `process()` を呼ぶ。
6. 共通の枠をかける（8.1）。
7. 出力に NaN か ∞ があれば、その区切りを無音にし、`reset()` を呼び、記録に残す。

格子は、始まりと、止めたとき・飛んだときに 0 へ戻す。

### 7.2 なめらかさ

| つまみの動き | つなぎ方 |
| --- | --- |
| 急に変わった（画面で動かした、点が 1 つだけ届いた） | `smooth_ms` かけて、直線で目標に着く。途中でまた変わったら、残りとまとめてつなぎ直す。遅れは平均で `smooth_ms` の半分 |
| ホストが線で送ってきた（VST3 の、点と点のあいだ） | そのまま付いていく。遅れは格子 1 つ（48 kHz で 0.7 ms） |
| 線だが、全範囲を `smooth_ms` で動くより速い | 速すぎる分だけを、急に変わったときと同じようにつなぐ |
| 読み込みと `reset()` のあと | すぐ目標の値にする |

格子の中は直線でつなぐ。線かどうかは、同じ傾きが格子の半分より長く続いたかで決める。どの場合も、ブロックの区切り方が違っても同じ音になり、つまみの値は、それまでに指された値の範囲から出ない。

VST3 では、1 ブロックに届いた点と点のあいだを、VST3 の決まりどおり直線でつないでから、格子の頭の値を読む。

### 7.3 遅延が変わる設定

`restart = true` のパラメータが変わると、ホストに作り直しを頼む。作り直しまでは前の設定で鳴らす。AU と AAX では、VOLUND の追加分が作り直しを行う。

### 7.4 休み

| 場面 | すること |
| --- | --- |
| 入力とサイドチェーンが、`memory()` 秒と遅延のぶんだけ続けて無音 | 製品の処理を呼ばず、無音を出す。CLAP と VST3 のホストには、出力が無音だと伝える |
| 休んでいる間に動いたつまみ | なめらかにつながず、すぐ目標の値にする |
| 音が戻った | `reset()` を呼び、`control()` から始める。格子の途中で戻ったら、格子の頭までさかのぼる |
| Bypass が効いている | 製品の処理を呼ばず、遅延をそろえた原音を出す。戻すときは `reset()` を呼び、遅延のぶんがそろうまで原音を出す |
| `memory()` が 3,600 秒以上 | 休まない |

## 8. 共通の枠

### 8.1 順番

順番：入力 → 製品の処理 → Auto gain → Mix → Output → Delta → Bypass

- Mix、Delta、Bypass の原音は、製品の遅延と同じだけ遅らせてそろえる。
- Auto gain は ±18 dB まで、2 秒で追いかける。−60 LUFS 以下では動かさない（土台と同じ値）。
- Bypass は 10 ms で切り替える。遅延は変えない。

### 8.2 録音スイッチ

| 項目 | 決まり |
| --- | --- |
| 届く範囲 | 同じ DAW のプロセスにある、すべての VOLUND 製プラグイン。作者が違っても届く |
| 切り替える時 | 再生が止まっているとき。再生中に押したら、止まってから切り替える |
| すること | `Setup.live = true` で `prepare()` をやり直し、遅延 0 をホストに知らせる |
| `bypass` の製品 | 原音をそのまま通し、窓に「録音中は素通し」と出す |
| 保存 | しない。開いたときは必ず切れている |
| 連絡の形 | バージョン番号を付ける。知らないバージョンの相手は無視する |
| 標準の音の部品 | どれも、`live` のとき遅延 0 で動く |

### 8.3 記憶

| 項目 | 決まり |
| --- | --- |
| 単位 | 格子（32 サンプル） |
| 指紋 | 128 ビット。入力とサイドチェーンの音、全パラメータの値、`Saved` などの番号、テンポと拍子、サンプルレート、製品のバージョンから作る |
| 同じとみなす条件 | 始まりからの指紋が全部同じ。または、直前の `memory()` 秒ぶんの指紋が全部同じ |
| 保存点 | 追いつく計算が 10 ms 以内で終わる間隔で、音の記憶を丸ごと写す |
| 切り替え | 覚えた音を鳴らしながら裏で追いつき、5 ms かけて移る。合わせて 20 ms 以内、`memory()` が 1 秒を超える製品は 200 ms 以内 |
| 置き場所 | メモリに 256 MB まで、あふれた分は SSD に 4 GB まで（全プラグインの合計）。古い順に消す |
| 覚えない製品 | 覚えても 10 倍速くならない軽い製品と、`audio.replay = false` の製品 |
| 使わない場面 | 書き出し中と、録音スイッチが入っているとき |
| 後片付け | 本人だけが読めるファイルにする。DAW を閉じたら消す。落ちて残った分は、次の起動で消す |

## 9. 保存の形式

数はすべてリトルエンディアン。

| 位置 | 大きさ | 中身 |
| --- | --- | --- |
| 0 | 6 | `VOLUND` |
| 6 | 2 | 形式のバージョン（1） |
| 8 | 4 | ここから後ろの長さ |
| 12 | | 塊の並び：種類 4 文字、長さ 4、CRC-32 4、中身 |

| 種類 | 中身 |
| --- | --- |
| `INFO` | 製品の ID とバージョン（UTF-8） |
| `PARM` | 個数 4、続けて番号 4 と値 8（ホスト値ではなく、人が読む単位の値）の組 |
| `SAVE` | `volund::Saved<T>` の中身。型ごとのバージョン番号を付ける |

読み込みの決まり：

- 長さか CRC が合わなければ、何も変えずに失敗を返す。一部だけ反映しない。
- 知らない種類の塊と、知らない番号は読み飛ばす。足りないパラメータは既定値。
- 新しい形式のバージョンは断る。推測で読まない。
- 先頭が違うときは、製品が用意した読み替え（`legacy()`）を 1 回だけ試す。前からある製品を移すときに使う。

## 10. プリセット

拡張子は `.vpreset`。UTF-8 の文字ファイルで、置き場所は `書類/<作者>/<製品>/Presets`。

```text
VOLUND-PRESET 1
plugin=com.example.first-blade
name=Warm Bus
drive=9.5
tone=8000
shape=Soft
```

- 256 KB、8,192 行、1 行 1,024 バイトまで（土台と同じ値）。他人からもらうファイルとして扱い、信用しない。
- 書いていないパラメータは既定値。知らない ID と、正しくない値は読み飛ばし、数を知らせる。
- 一時ファイルに書いてから置き換える。

## 11. 画面

### 11.1 部品

```html
<v-panel>
  <v-knob param="drive"></v-knob>
  <v-knob param="tone"></v-knob>
  <v-switch param="shape"></v-switch>
  <v-knob param="volund.mix"></v-knob>
  <v-knob param="volund.output"></v-knob>
  <v-meter source="output"></v-meter>
</v-panel>
```

| 部品 | 使いどころ |
| --- | --- |
| `v-knob`・`v-slider`・`v-number` | 連続する値 |
| `v-switch`・`v-select` | 段階 |
| `v-meter` | `input`・`output`・`readout` の値 |
| `v-graph` | 曲線（値の並び） |
| `v-button` | `[[action]]` |
| `v-panel`・`v-label` | 並べ方と文字 |

どの値の部品も、ドラッグ、ホイール、ダブルクリックで既定値、数値の直接入力、矢印キーで動く。`help` の文を説明として出し、読み上げ用の名前にも使う。

### 11.2 JavaScript

```js
const drive = volund.param("drive");
drive.value;                       // 人が読む単位の値
drive.text;                        // "6.0 dB"
drive.set(9.5);                    // ホストの自動化にも記録される
drive.onChange(v => { /* … */ });
volund.readout("gr");              // [[readout]] の値
volund.action("learn", "start");   // [[action]] を呼ぶ
```

約束するのはこの API だけ。ページと C++ の間でやり取りする文字の形は約束しない。

### 11.3 決まり

- 更新は 1 秒に 30 回。窓を閉じている間は 0 回。
- 外への通信は、ページの設定（Content-Security-Policy の `default-src 'none'`）で止める。
- ページから届いたものは、長さ・番号・範囲を確かめてから使う。1 回 1 MB まで。
- 画面の試し見は `volund live --ui`。ブラウザで開き、擬似の値で動かす。

### 11.4 2 つの描き方

| | 軽い窓（`light`） | 自由な窓（`web`） |
| --- | --- | --- |
| 選ばれる条件 | `ui/index.html` に `v-` の部品と、色などの変数だけがある。またはファイルがない | それ以外 |
| 描くもの | VOLUND（CPU で描く） | OS の WebView |
| 日本語の入力 | OS の入力欄を重ねる | そのまま |
| 読み上げ | 部品を OS の仕組みに登録する | WebView に任せる |
| ブラウザの共有 | 使わない | Windows は同じ作者のプラグインで 1 つ、Linux は同じ DAW で 1 つ。macOS は未確認 |

- どちらも、窓を閉じたらメモリを返す。
- `forge` は、どちらを選んだかを出す。`web` になったときは、その理由になった行も出す。
- `ui.engine = "light"` と書いてあるのに軽い窓で描けない書き方があれば、エラーにする。

## 12. 形式ごとの対応

「直接」は VOLUND の口が受け持つもの、「変換」は clap-wrapper v0.16.0 が受け持つもの、「追加」は変換に VOLUND が足すもの。

| 機能 | CLAP | VST3 | AU | AAX |
| --- | --- | --- | --- | --- |
| パラメータと自動化 | 直接 | 直接 | 変換 | 変換 |
| Bypass | 直接 | 直接 | 変換 | 追加 |
| サイドチェーン | 直接 | 直接 | 変換（実機は未確認） | 追加 |
| 遅延 | 直接 | 直接 | 変換 | 変換 |
| 残響の長さ | 直接 | 直接 | 変換 | 対応する仕組みがない |
| 作り直しの依頼 | 直接 | 直接 | 追加 | 追加 |
| 書き出し中の知らせ | 直接 | 直接 | 追加 | 追加 |
| 操作卓のページ | 直接 | なし | なし | 追加 |
| ゲインリダクション | 下書き段階の拡張 | なし | なし | 追加 |

## 13. コマンド

どのコマンドにも `--help`・`--json`・`--quiet`・`--lang ja|en`・`-C <フォルダ>` がある。`volund --version` でバージョンを出す。

| コマンド | 主な指定 | すること |
| --- | --- | --- |
| `new <名前>` | `--id`・`--maker` | ひな形を作る。空でないフォルダには作らない |
| `check` | `--all <フォルダ>`・`--break` | 検査 C だけ。10 秒以内 |
| `forge` | `--format`・`--debug`・`--clean` | ビルドする。`check` に落ちたら始めない |
| `live` | `--isolate process\|off`・`--ui`・`--remove` | 差し替えながら開発する |
| `temper` | `--quick`・`--only S01,R03`・`--record` | 検査する。`--quick` は 60 秒以内。`--record` は今の音と保存データを記録する |
| `listen` | `--set drive=12`・`--input a.wav`・`--compare <前のビルド>` | 音を測る（16 章） |
| `look` | `--set`・`--zoom`・`--size` | 画面を画像にする（16 章） |
| `explain <番号>` | | 原因、直し方、直した例を出す |
| `mcp` | `--root` | AI アプリとつなぐ（17 章） |
| `seal` | `--target mac\|win\|aax`・`--dry-run` | 署名し、確かめる |
| `ship` | `--dry-run`・`--publish` | 配布物を作る |
| `doctor` | | 足りない道具と、入れるコマンドか URL を出す。勝手に入れない |

| 終了コード | 意味 |
| --- | --- |
| 0 | 成功 |
| 1 | 検査に不合格 |
| 2 | 使い方か設定の誤り |
| 3 | 道具か SDK が足りない |
| 4 | ビルドの失敗 |
| 5 | 人の確認が要る |
| 130 | 途中で止めた |

エラーは標準エラー出力に出す。端末への出力は 60 行まで、続きは `build/log/` に書く。

## 14. 機械向けの出力

`--json` の形は全コマンド共通。標準出力には、この JSON だけを出す。

```json
{
  "volund": "0.1.0",
  "command": "temper",
  "ok": false,
  "summary": "47 項目中 44 合格、1 不合格、2 未実施",
  "relaxed": [],
  "problems": [
    {
      "code": "R01",
      "severity": "error",
      "title": "音声スレッドでメモリを確保した",
      "where": { "file": "src/first_blade.cpp", "line": 19 },
      "found": "3 回",
      "expected": "0 回",
      "why": "process() の中で std::vector の大きさを変えている",
      "fix": "prepare() で必要な大きさを確保しておく",
      "explain": "volund explain R01"
    }
  ],
  "skipped": [
    { "code": "F03", "reason": "auval は macOS にしかない" },
    { "code": "F04", "reason": "VOLUND_AAX_SDK が設定されていない" }
  ],
  "files": { "report": "build/temper/report.html" }
}
```

- `relaxed` には、基準をゆるめた項目と理由が入る。空でないときは、`summary` にも必ず書く。
- `where`・`why`・`fix` は、分かるときだけ入れる。推測で埋めない。
- 項目は足すことはあっても、消したり意味を変えたりしない。

## 15. 検査項目

### C 設定と番号（7）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| C01 | `volund.toml` の形・型・範囲 | JSON Schema と同じ決まりに合う |
| C02 | ID と 4 文字コードの形 | 3.2 のとおり |
| C03 | 番号の互換 | 消えた・変わった番号が 0 |
| C04 | 製品どうしの重なり（`--all`） | 0 |
| C05 | AAX の指定もれ | 分類・チャンネル構成・ページがそろい、短い名前が重ならない |
| C06 | 入れてはいけないもの | AAX の SDK・鍵・`live` で作ったものが 0 |
| C07 | 説明 | すべてのパラメータとボタンに `help` がある |

### S 音（18）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| S01 | ブロックの長さを変えても同じ音（1・7・32・64・480・1024・4096） | 差が −120 dBFS 未満 |
| S02 | 44.1〜192 kHz の 6 つのレート | 全部で S・P に合格 |
| S03 | 報告した遅延と、測った遅延 | 差が 0 サンプル |
| S04 | 報告した残響の長さ | 測った長さ以上 |
| S05 | `reset()` のあと | 残る音がない。次の音は、新しく作ったときとビット単位で同じ |
| S06 | NaN・∞・極端に大きい入力 | 次のブロックまでに有限の値へ戻る |
| S07 | 無音とごく小さい値での重さ | 普段の 2 倍以内 |
| S08 | 0・1 フレームと、約束より長いブロック | 落ちない、音が同じ |
| S09 | レートとブロック長を変えて入れ直す | 新しく作ったときと同じ音 |
| S10 | 同じ書き出しを 2 回 | ビット単位で同じ |
| S11 | テンポ・拍子・小節位置の異常な値 | 落ちない、時間が 5 倍を超えない |
| S12 | モノ・ステレオ・サイドチェーンなし | 落ちない、有限の値 |
| S13 | Mix 0 % と Bypass | 遅延をそろえた原音と −120 dBFS 未満 |
| S14 | 前のバージョンとの音の差 | 記録と −120 dBFS 未満。変えたつもりなら `--record` で記録し直す |
| S15 | 録音スイッチ | 報告した遅延も、測った遅延も 0 サンプル。`bypass` の製品は原音と同じ |
| S16 | 音の記憶を丸ごと写し、進めてから戻す | 戻したあとの音がビット単位で同じ |
| S17 | 途中から再生する | `memory()` 秒のあと、最初から再生した音と −120 dBFS 未満 |
| S18 | 記憶から返した音 | 始まりから同じならビット単位で同じ、途中からなら −120 dBFS 未満。つまみを触ったあとは、8.3 の時間内に戻る |

### P パラメータと保存（6）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| P01 | 全部の端の値と、乱数の設定 | 有限の値。+24 dBFS を超えない |
| P02 | 保存して読み込む | 同じ値、同じ音 |
| P03 | 途中で切れた・1 バイト壊れた・でたらめな保存 | 落ちない。設定が変わらない |
| P04 | `tests/states/` の古い保存 | すべて読める |
| P05 | つまみの操作の記録 | 始めと終わりが必ず対になる |
| P06 | 値 → 文字 → 値 → 文字 | 2 つの文字が同じ |

### R 実時間の安全（5）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| R01 | 音声スレッドでのメモリ確保 | 0 回 |
| R02 | 音声スレッドでのロックと待ち（clang の `-fsanitize=realtime`） | 0 回 |
| R03 | 音声・画面・メインを同時に動かす（ThreadSanitizer） | 競合 0 |
| R04 | メモリ破壊と未定義の動作（Address・UndefinedBehavior） | 0 |
| R05 | 開け閉めを 100 回 | 使うメモリが増え続けない |

### U 画面（6）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| U01 | 開く | エラー 0、外への通信 0 |
| U02 | 部品とパラメータの結び付き | 結び付かない部品 0、画面から動かせないパラメータ 0 |
| U03 | キーボードだけの操作 | すべての値を動かせる。名前がある |
| U04 | 75〜200 % | はみ出し・重なり 0 |
| U05 | 初回・プリセットなし・エラーの画面 | それぞれ表示がある |
| U06 | 軽い窓と WebView の見た目 | 部品の位置のずれが 1 画素以内 |

### F 形式（5）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| F01 | clap-validator | 不合格 0 |
| F02 | Steinberg の VST3 validator | 不合格 0 |
| F03 | auval（macOS） | 成功 |
| F04 | AAX の記述（SDK があるとき） | 番号・分類・構成が `volund.lock` と同じ |
| F05 | Pro Tools の確認表 | 人が記録し、全部に結果がある |

`--quick` は C 全部と、S01・S03・S06・S15・S16・P02・P03・R01・U01・U02・F01。

## 16. listen と look

### 16.1 listen

中に持っている試験音か、渡した WAV を通し、測った結果を返す。

| 試験音 | 分かること |
| --- | --- |
| 1 kHz の正弦波（−18・−6 dBFS） | 音量、歪み率、倍音 |
| 20 Hz〜20 kHz の掃引 | 周波数特性 |
| 高い音 2 つ | 折り返し雑音、混変調 |
| 1 サンプルのパルス | 遅延、残響 |
| 急に大きくなり、急に小さくなる音 | 立ち上がりと戻りの時間、ゲインの変化 |
| ピンクノイズ | ラウドネスの差 |
| 無音 | 雑音 |

出力（数字は書き方の例）：

```json
{
  "volund": "0.1.0",
  "command": "listen",
  "ok": true,
  "summary": "3 次の倍音が主。1 kHz で +9.9 dB。折り返し雑音は −71 dB",
  "settings": { "drive": 12.0, "tone": 12000.0, "shape": "Soft" },
  "level": { "in_lufs": -18.0, "out_lufs": -10.4, "true_peak_dbtp": -2.1 },
  "sine_1k_-18": { "out_dbfs": -8.1, "thd_percent": 6.2, "harmonics_db": { "2": -80.1, "3": -24.3 } },
  "response_db": { "100": 0.0, "1000": 0.0, "10000": -2.1 },
  "alias_db": -71.0,
  "latency_samples": 0,
  "files": { "spectrum": "build/listen/spectrum.png", "response": "build/listen/response.png" }
}
```

`--compare` を付けると、前のビルドとの差だけを大きい順に返す。良し悪しは判断しない。測った事実だけを返す。

### 16.2 look

指定した設定と大きさの画面を PNG にし、部品の一覧（種類・結び付いたパラメータ・位置・名前・今の文字）を JSON で返す。DAW は要らない。

## 17. AI とのつなぎ口

### 17.1 AI 用の説明書

`docs/ai.md`。300 行以内、1 ファイルで完結させる。載せたコードと設定は、VOLUND の自動テストで毎回ビルドする。`volund new` が作る `AGENTS.md` から案内する。

### 17.2 volund mcp

- MCP の標準入出力で動く。道具は `check`・`forge`・`temper`・`listen`・`look` の 5 つ。返すものは `--json` と同じ。
- 触れるのは `--root` で渡した製品のフォルダの中だけ。外を指すパスは断る。
- エラーは「種類、もう一度試してよいか、説明」を返す。
- `seal`・`ship`・`check --break` は出さない。

### 17.3 利用者の AI とのつなぎ口

| 決まり | 内容 |
| --- | --- |
| 始め方 | 利用者が窓のスイッチを入れる。初期設定はオフ。DAW を閉じるとオフに戻る |
| つなぎ方 | 同じ PC の同じ利用者だけが開ける口（Windows は名前付きパイプ、ほかは UNIX ソケット）。ネットワークの口は開けない |
| 読めるもの | パラメータの名前・説明・範囲・今の値、測った数字 |
| 読めないもの | 音そのもの、トラック名、ファイルの場所、ライセンス |
| できること | 値の組を「提案」する。1 回に 1 つ、10 分で消える |
| 決めるのは | 利用者。元の音と切り替えて聴き、「採用」か「取り消し」を押す。採用も 1 回で元に戻せる |
| 本番中 | 「固定」を押すと、提案も受け付けない |

つなぐ相手の AI アプリ用に、小さな中継の実行ファイルを `ship` が同梱する。

### 17.4 人だけの操作

`ship --publish`・`check --break`・基準をゆるめたままの `ship` は、対話できる端末で決まった文字を打ち込んだときだけ進む。端末でなければ終了コード 5 で止まる。自動ビルドから公開したいときは、そのサービスの承認の仕組みを使い、承認済みの印を環境変数で渡す。

## 18. 鞘

### 18.1 差し替え

1. `volund live` が、鞘を今の利用者のプラグインのフォルダに入れる。
2. ファイルが変わると、変わった分だけビルドし、違う名前のファイルに書く。
3. 鞘が新しい中身を読み込み、設定を写し、次の格子から 20 ms で移る。
4. 古い中身を片づける。ライブラリは降ろさない（後始末が残っていると落ちるため）。

パラメータが増減したら、ホストに作り直しを頼む。AAX は動作中の増減ができないので、入れ直すように窓に出す。

### 18.2 隔離

| 項目 | 値 |
| --- | --- |
| 子プロセスの単位 | 1 製品に 1 つ。`--isolate process` で使う |
| その場で待つ方式の上限 | ブロックの長さの半分、最長 2 ms。過ぎたら遅延をそろえた原音を出し、回数を窓に出す |
| 1 ブロック遅らせる方式 | 最大ブロック長を遅延に足して報告する |
| 固まったとみなす | 1 秒返事がないとき |
| 作り直し | 自動で行う。60 秒に 3 回落ちたら止め、窓にボタンを出す |
| 戻す設定 | 鞘が持つ最新のパラメータと、最後に保存したデータ |
| 記録 | 落ちた場所と製品のバージョン。PC の中にだけ置き、送らない |

## 19. 署名と出荷

### 19.1 環境変数

| 名前 | 使うもの |
| --- | --- |
| `VOLUND_AAX_SDK` | AAX の SDK の場所 |
| `VOLUND_MAC_CERT_P12`・`VOLUND_MAC_CERT_PASSWORD` | Developer ID の証明書（Base64）とパスワード |
| `VOLUND_ASC_KEY_ID`・`VOLUND_ASC_ISSUER_ID`・`VOLUND_ASC_KEY_P8` | 公証用の App Store Connect の API キー |

Windows と AAX は、署名と確認のコマンドを設定に書く。`{file}` が置き換わる。秘密は環境変数の名前で書く。

```toml
[sign.windows]
command = "signtool sign /fd SHA256 /tr https://timestamp.example.com /td SHA256 {file}"
verify  = "signtool verify /pa {file}"
```

### 19.2 できるもの

```text
dist/1.2.0/
  First-Blade-1.2.0-macOS.pkg
  First-Blade-1.2.0-Windows.exe
  First-Blade-1.2.0-Linux.tar.gz
  latest.json                  バージョン、日付、ファイルごとの大きさと SHA-256
  THIRD-PARTY-NOTICES.txt      使った部品のライセンス全文
  CHANGES.md
  seal.json                    署名と確認の結果
  temper.json                  検査の結果
```

`temper` の全項目に通っていないもの、署名の確認がないもの、`live` で作ったものは出荷しない。

## 20. ライセンス認証と更新（任意）

`[license]` を書いたときだけ入る。

| 項目 | 意味 |
| --- | --- |
| `tag` | ライセンスファイルの 1 行目。既定は `VOLUND-LICENSE 1`。発行済みのものがあれば、その文字にする |
| `folder` | 置き場所 |
| `keys` | 公開鍵。番号付きで複数持てる（鍵を替えるため） |
| `server` | 有効化と更新確認のサーバー |
| `products` | この製品を開ける名前 |

- 署名は Ed25519。確かめるのに通信は要らない。
- PC を見分ける値は、元の番号を送らず、塩を加えたハッシュにする。
- 更新の情報も署名する。確かめられた、今より新しいバージョンだけを知らせる。

## 21. 互換の約束

| もの | 0.x の間 | 1.0 から |
| --- | --- | --- |
| 保存の形式、プリセット、`volund.lock` | 0.1 で作ったものを、ずっと読める | 同じ |
| 番号 | 変わらない | 同じ |
| 録音スイッチの連絡の形 | 足すだけ | 同じ |
| `include/volund/` の API、JavaScript の API、`volund.toml` | 変わることがある。変更点と直し方を書く | 大きいバージョンを上げるときだけ変える |
| `--json` の項目 | 足すだけ | 同じ |
| それ以外（`src/`、ページとのやり取りの文字） | 約束しない | 約束しない |

## 22. 対応環境

| OS | 作る | 動かす |
| --- | --- | --- |
| Windows | 10・11（x64）、Visual Studio 2022 | 10・11（x64）、WebView2 |
| macOS | Xcode 15 以上 | 11 以上、Apple シリコンと Intel の両対応 |
| Linux | GCC 11 か Clang 15 以上 | x64、GTK 3 と WebKitGTK。AAX と AU はない |

ほかに CMake 3.21 以上、Python 3.11 以上。Windows の ARM は対象外（今の clap-wrapper が、ARM では AAX を作れない）。

## 23. 上限

| もの | 上限 |
| --- | --- |
| パラメータ | 1,024 個 |
| 保存データ | 64 MB |
| プリセット | 256 KB |
| 記憶 | メモリ 256 MB、SSD 4 GB（全プラグインの合計） |
| 画面からの 1 回の知らせ | 1 MB |
| 画面のファイル全体 | 16 MB |
| 端末への出力 | 60 行 |
| AI からの提案 | 同時に 1 つ、10 分 |
