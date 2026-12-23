# VOLUND で製品を作る（AI 用の説明書）

この 1 ファイルだけで、オーディオプラグインを 1 つ作れる。書いてあるのは今動くことだけで、まだないものは 8 章にまとめた。

製品が書くのは、次の 2 つだけ。ホストとのやりとり、つまみのなめらかさ、保存と読み込み、Bypass・Mix・Output は VOLUND が受け持つ。

- `volund.toml`：製品の情報とつまみ。つまみを足す・変えるのは、ここだけ
- `src/` の .cpp：音の処理。クラス 1 つと、`VOLUND_PLUGIN(クラス名)` の 1 行。`src/` の下の .cpp は全部ビルドされるので、分けて書いてもよい

作れるのは、音を受けて音を返すエフェクト（モノとステレオ）の CLAP と VST3。動く見本は `examples/` にある。

## 1. 作る順番

```bash
volund new key-duck       # ひな形を作る。中身は、動く歪みの見本
cd key-duck
# volund.toml と src/key_duck.cpp を、作りたいものに書き換える
volund check              # 設定を確かめ、つまみの番号を volund.lock に書く
volund forge              # ビルドする。build/ に .clap と .vst3 ができる
volund temper             # できたものを検査する。--quick なら短い検査だけ
```

- `volund` は、VOLUND のフォルダの `bin/volund`（Windows は `bin\volund.cmd`）。Python 3.11 以上、CMake 3.21 以上、ninja、C++17 のコンパイラ（Linux なら GCC 11 か Clang 15 以上）が要る。足りなければ、入れ方を出して終了コード 3 で止まる。
- `new` は、名前から `id`・`name`・`class`・ファイル名を決める。`summary`・`features`・`[frame]`・`[[param]]` は見本のものなので、必ず書き換える。
- `temper` は、公式の検査の `clap-validator` と `vst3-validator` も動かす。PATH に置くか、`VOLUND_CLAP_VALIDATOR`・`VOLUND_VST3_VALIDATOR` で場所を教える。コンパイラは `CXX`、VOLUND の土台を覚えておくフォルダは `VOLUND_CACHE` で選べる。
- 問題には、見つかった値・正しい値・原因・直し方が付く。番号の意味と直した例は `volund explain S04`。
- 「未実施」は合格ではない。不合格も未実施も、理由を付けて人に伝える。基準をゆるめて通さない。
- どのコマンドにも `--json`・`--quiet`・`--lang ja|en`・`-C <フォルダ>` がある。ほかに `check --all <フォルダ>`（製品どうしの重なりも見る）、`forge --debug`・`--clean`・`--format clap`、`temper --only S01,R01`。
- `--json` では、標準出力が JSON だけになる。`ok`、`summary`、`problems`（`severity`・`code`・`title`・`where`・`found`・`expected`・`why`・`fix`。分からない項目は出ない）、`skipped`（未実施の理由）、`files` を読む。
- 終了コード：0 成功、1 検査に不合格、2 使い方か設定の誤り、3 道具が足りない、4 ビルドの失敗、5 人の確認が要る、130 中断。

## 2. volund.toml

知らない項目はエラーになる。

| 項目 | 既定 | 決まり |
| --- | --- | --- |
| `plugin.id` | 必須 | 小文字・数字・`-` を「.」でつなぐ。128 文字まで。公開したら変えない |
| `plugin.name` | 必須 | 64 文字まで。ファイルの名前になるので、`< > : " / \ \| ? *` と、前後の空白と「.」は使えない |
| `plugin.version` | 必須 | `1.2.3` の形 |
| `plugin.class` | 必須 | C++ のクラス名。`VOLUND_PLUGIN` に渡す名前と同じにする |
| `plugin.kind` | `"effect"` | 今は `effect` だけ |
| `plugin.summary` | 必須 | 何をする製品か。200 文字まで |
| `plugin.features` | 必須 | 下の分類から 1 つ以上 |
| `maker.name`・`maker.code` | 必須 | 作者の名前（64 文字まで）と、英数字 4 文字の印（大文字を 1 つ以上。公開したら変えない） |
| `maker.url` | なし | `https://` で始まる。255 文字まで |
| `formats.build` | `["clap", "vst3", "au"]` | 今の OS で作れないものは、理由を出して飛ばす |
| `audio.layouts` | `["mono", "stereo"]` | 使えるチャンネル数。入力と出力は同じ数になる。`["stereo"]` なら、いつも 2 チャンネル |
| `audio.sidechain` | `false` | 2 つ目の入力（`b.side`）を付ける |
| `audio.replay` | `true` | 重い製品では、同じ所の 2 回目から、覚えた音を返す（4 章の「記憶」）。`false` で、いつも計算する |
| `frame.mix` | `false` | Mix（`volund.mix`、0〜100 %）を付ける。初めの値は 100 % で、変えられない |
| `frame.output` | `false` | Output（`volund.output`、−24〜24 dB、初めは 0）を付ける |
| `frame.autogain` | `false` | 処理の前と後で聞こえる大きさをそろえるスイッチ（`volund.autogain`）を付ける |
| `frame.delta` | `false` | 処理で変わった分だけを聴くスイッチ（`volund.delta`）を付ける |

分類：`analyzer` `filter` `phaser` `equalizer` `de-esser` `phase-vocoder` `granular` `frequency-shifter` `pitch-shifter` `distortion` `transient-shaper` `compressor` `expander` `gate` `limiter` `flanger` `chorus` `delay` `reverb` `tremolo` `glitch` `utility` `pitch-correction` `restoration` `multi-effects` `mixing` `mastering`

### 2.1 つまみ（`[[param]]`、1,024 個まで）

| 項目 | 既定 | 決まり |
| --- | --- | --- |
| `id` | 必須 | 英小文字で始まる、小文字・数字・`_`・「.」。64 文字まで。`volund.` で始めない。公開したら変えない |
| `name`・`help` | 必須 | 名前（32 文字まで）と、何が変わるか・どんなときに使うか（200 文字まで） |
| `automate` | `true` | `false` は、試し聴きのように、ホストに記録させないもの |
| `restart` | `false` | `true` は、変わったら `prepare()` からやり直すもの。遅延の長さが変わるつまみに付ける。自動化はできなくなる |
| 連続の値：`min`・`max`・`default` | 必須 | `min < max`。`default` は範囲の中 |
| `unit` | なし | 16 文字まで。`"dB"` なら C++ で `.gain(i)` が使える。`"Hz"` は 1,000 から kHz、`"ms"` は 1,000 から s で表示する |
| `curve`・`k` | `"lin"` | つまみの位置と値の関係。下の表 |
| `smooth_ms` | `20` | 急に変わったとき、この時間で、直線で新しい値に着く。0〜1000。0 なら、次の格子ですぐ変わる |
| `min_label`・`max_label` | なし | 端での表示（`"Off"` など）。32 文字まで |
| 段階の値：`steps` | 必須 | 段階の名前。2〜128 個、1 つ 32 文字まで。`default` は段階の名前で書く。連続の値の項目は書けない |

| `curve` | x（0〜1）での値 | 使いどころ | 条件 |
| --- | --- | --- | --- |
| `lin` | min + x (max − min) | dB、% | |
| `log` | min (max / min)^x | 周波数、時間 | min > 0 |
| `skew` | min + (max − min) x^k | 0 から始まる時間や量 | `k` が必要。大きいほど、小さい値が細かい |
| `symlog` | 中央が 0 で、0 の近くが細かい | 広い ± の値 | min = −max。`k` の既定は 2000 |
| `fader` | 0.25・0.5・0.75・1 で −50・−20・0・10 dB。左端は無音（Off） | 音量 | min = −100、max = 10、`unit = "dB"` |

C++ では、`id` の「.」が `_` になる（`filter.type` は `p.filter_type`）。段階のつまみは型もできる（`FilterType`）。段階の名前は `Soft Clip` → `Soft_Clip`、`1/4` → `_1_4`、`-6 dB` → `Minus6_dB`。できた名前は、`forge` のあとに `build/gen/volund.gen.hpp` で確かめられる。

### 2.2 ページと番号

- `[[page]]`（`name` と、1〜8 個の `params`）は、ホストの操作卓に出す並び。今は CLAP だけで使う。書かなければ、製品のつまみ、枠のつまみの順に 8 個ずつ並ぶ。
- つまみの番号は `volund.lock` に残る。ホストはこの番号で値を覚えるので、人も AI も直さず、`volund.toml` と一緒にコミットする。
- コミットしたら、つまみの範囲・曲線・段階の順番は変えられない（C03）。できるのは、新しい `id` で足す、消す、段階を末尾に足す、名前・説明・初めの値・単位・`smooth_ms` を直すこと。
- git を使っていないフォルダでは、コミットの前でも C03 になる。まだだれにも配っていなければ、`volund.lock` を消して `volund check` をやり直す。

## 3. C++ の API

`volund.gen.hpp` を読み込み、`volund::Effect<Params>` を継承したクラスを作り、どれか 1 つの .cpp の終わりに `VOLUND_PLUGIN(クラス名)` を 1 回だけ書く（形は 5 章の例）。C++17 で書く。円周率は数で書く（`std::numbers` は C++20 のもので、`M_PI` は標準にない）。

**格子**：32 サンプル（`volund::kGrid`）ごとの区切り。再生中は曲の頭から、止まっているときは鳴らし始めた所から数える。つまみの変化は、次の格子の頭から効く。

| 書く関数（どれも `override`） | 呼ばれるとき | すること |
| --- | --- | --- |
| `void process(volund::Block& b)`（必須） | 1〜32 サンプルごと。1 つの格子が何回かに分かれることもある | `b.out` を全部書く |
| `void control()` | 格子の頭で 1 回。`process()` の前 | つまみから係数を計算する |
| `void reset()` | `prepare()` のあと、止めた・飛んだとき、休み・Bypass・記憶から戻るとき | 音の記憶を全部、最初に戻す |
| `void prepare(const volund::Setup& s)` | 始まる前。サンプルレートや `restart` のつまみが変わったときも | 置き場を受け取り、レートで決まるものを計算する |
| `int latency() const` | `prepare()` のすぐあとに 1 回 | 遅延のサンプル数を返す。既定 0 |
| `double tail() const` | `reset()` のあとと、つまみが動いたとき | 入力が止まってから、音が 80 dB 下がるまでの秒数を返す。既定 0.1 |
| `double memory() const` | 同じころと、入力が無音のとき | 何秒前までの音が、今の音に影響するか（120 dB 下がるまで）を返す。既定 `tail() * 1.5` |

`prepare()` と `latency()` はメインスレッドで動く。ほかは音声スレッドでも動くので、4 章の決まりを守る。コンストラクタでは、つまみの値がまだ入っていないので読まない。

| つまみの読み方 | 返すもの |
| --- | --- |
| `p.drive[i]` | この `process()` の i 番目のサンプルでの値。なめらかにつないだ途中 |
| `p.drive.gain(i)` | 同じ値をゲインに直したもの。`unit = "dB"` のつまみにだけある |
| `p.tone.now()` | 格子の頭での値。`control()` で係数を作るときに使う |
| `p.size.target()` | つまみが指している値。`prepare()`・`reset()`・`tail()`・`memory()` で使う |
| `p.shape == Shape::Hard`、`switch (p.shape)` | 段階。値そのものは `p.shape.value()` |
| `p.tone.changed()` | 前の `control()` から変わったか。動いている途中と、`reset()` のあとの最初も `true` |
| `p.trim.write(v)` | 製品が決めた値をつまみに入れ、ホストに記録させる。次の格子から効く。段階なら `p.shape.write(Shape::Hard)` |

型は、連続が `volund::Range`（dB なら `volund::Level`）、段階が `volund::Choice<Shape>`。関数へは `const` の参照で渡す。

| `Setup s` と `Block b` | 意味 |
| --- | --- |
| `s.rate`（double）・`s.channels`・`s.offline` | サンプルレート、チャンネル数（1 か 2）、書き出し中か |
| `s.buffer<float>(n)` | n 個の置き場。数だけの構造体でもよい。0 で埋まっている。次の `prepare()` まで使える |
| `b.frames`・`b.channels` | サンプル数（1〜32）と、チャンネル数（1 か 2） |
| `b.in[c][i]`・`b.out[c][i]` | 入力と出力。必ず別の場所にある |
| `b.side[c][i]` | サイドチェーン。チャンネル数は `b.channels` に合わせてある。つながっていなければ `b.side` が `nullptr`。無音が来ることもある |
| `b.offset` | 格子の何番目から始まるか（0〜31）。`control()` で決めた値へ格子の中で直線につなぐなら、`(b.offset + i) / 32` の位置を使う |

- `rate()`：サンプルレート（float）。`prepare()` の中から使える。
- `transport()`：曲の位置。`control()` と `process()` で読む。`playing`、`tempo`（1 分の拍数）、`beat`（曲の頭からの拍）、`bar`（今の小節の頭の拍）、`numerator`・`denominator`（分からなければ 4/4）。拍は 4 分音符で数える。`tempo` は分からなければ 0 なので、そのときの速さも決めておく。
- `volund::gain(db)`：dB をゲインに直す（−120〜+60 dB）。`volund::kMaxChannels` は 2。

## 4. 守ること

**音声スレッド**（`process`・`control`・`reset`・`tail`・`memory`）
- メモリの確保と解放、ロック、待つこと、ファイル、文字の出力をしない。`std::vector` の大きさを変える、`std::string` や `std::function` を作る、も確保になる。
- 大きさが決まっている置き場は、クラスの中の配列にする。レートやつまみで変わるものは、`prepare()` の中で `s.buffer<float>(n)` から、毎回受け取り直す。
- つまみの範囲を C++ から読む口はない。長さが動くディレイの置き場は、いちばん長いときの大きさを定数で書く。

**入力と出力**
- `b.in` と `b.side` は読むだけ。`b.out` は、足し込まず、`b.channels` × `b.frames` の全部を毎回書く。2 チャンネル、32 サンプルと決めつけない。
- 入力の NaN と ∞ は、VOLUND が 0 に直す。極端に大きい値は来る。出力に NaN か ∞ を出すと、その格子の残りは無音になり、`reset()` が呼ばれる。例外を投げると無音になり、入れ直すまで止まる。
- 0 に近いごく小さい値への対策は要らない。VOLUND が 0 として扱う。

**格子**
- 段階、`now()`、`transport()` は、格子の途中では変わらない。係数の計算は `control()` に置く。
- `process()` が呼ばれた回数で何かを進めない。1 サンプルごとに進めるか、`control()` で進める。
- 左右で 1 つの値を共有する（音量を追うなど）なら、サンプルを外側、チャンネルを内側のループにする。逆にすると、区切りの長さで結果が変わる。

**記憶**
- `reset()` のあとの音は、新しく作ったときとビット単位で同じにする。フィルター、ディレイ、揺れ（LFO）の位置、乱数の種、自分でなめらかにした値を、全部戻す。
- 入力とサイドチェーンの無音が `memory()` 秒続くと、VOLUND は計算を休み、音が戻ったら `reset()` から始める。
- 重い製品では、同じ所を同じ音と設定で通った 2 回目から、`process()` を呼ばずに覚えた音を返す。何かが変わったら、`reset()` してから `memory()` 秒前の音を通し直して追いつく。だから、音を決めてよいのは、入力・つまみ・`transport()` と、`reset()` で戻るものだけ。時刻、`std::random_device`、`static` な変数、ほかの 1 個との共有で音を決めない。
- 無音の間も揺れを進めたいなら、`memory()` で `std::numeric_limits<double>::infinity()` を返す。入力がなくても鳴る製品（雑音、発振）は、`tail()` でこれを返す。
- `tail()` と `memory()` に、`latency()` の分を入れない（VOLUND が足す）。
- 残る秒数の目安：T 秒ごとに g 倍で繰り返すなら T (1 + ln 0.0001 / ln g)（`memory()` は 0.000001）。時定数 t 秒で消えるなら 9.3 t（`memory()` は 13.9 t）。

**そのほか**
- Mix・Output・Bypass を自分で書かない。`[frame]` で選ぶ。混ぜる原音は、VOLUND が `latency()` の分だけ遅らせてそろえる。
- 音を決める値は、全部つまみにする。保存されるのは、つまみだけ。
- `write()` は、人が頼んで値が決まったときに 1 回だけ呼ぶ。頼まれていないのに書くと、公式の検査に落ちる。聴いて決める製品なら、`Off`・`On` のつまみ（`automate = false`）を作り、`Off` に戻ったときに書く。

## 5. 例：サイドチェーンで下げる

置き場、先読みの遅延、作り直すつまみ、段階、サイドチェーンを使う。`volund new key-duck` が作った 2 つのファイルに上書きすれば、ビルドできる。

```toml
[plugin]
id       = "com.example.key-duck"
name     = "Key Duck"
version  = "0.1.0"
class    = "KeyDuck"
summary  = "サイドチェーンが鳴っている間、音を下げる"
features = ["compressor"]

[maker]
name = "Example Audio"
code = "Exmp"

[audio]
sidechain = true

[[param]]
id      = "amount"
name    = "Amount"
help    = "サイドチェーンがいちばん大きいときに下げる量"
unit    = "dB"
min     = 0.0
max     = 24.0
default = 12.0

[[param]]
id      = "speed"
name    = "Speed"
help    = "音量が戻る速さ。速い曲なら Fast"
steps   = ["Fast", "Slow"]
default = "Fast"

[[param]]
id      = "ahead"
name    = "Look Ahead"
help    = "先読み。長いほど、鍵の音の頭から下がる。その分、製品の遅延が増える"
unit    = "ms"
min     = 0.0
max     = 10.0
default = 5.0
restart = true
```

```cpp
#include "volund.gen.hpp"  // volund.toml から作られる。Params と、段階の型が入っている
#include <algorithm>
#include <cmath>

// サイドチェーンが鳴っている間、音を下げる。音を少し遅らせて、鍵の音の頭に間に合わせる
class KeyDuck final : public volund::Effect<Params> {
    float* line_[volund::kMaxChannels] = {};  // 遅らせるための輪
    int ahead_ = 0, at_ = 0, channels_ = 0;
    float level_ = 0.0f, rise_ = 0.0f, fall_ = 0.0f;

    double seconds() const { return p.speed == Speed::Fast ? 0.1 : 0.4; }  // 戻りの時定数
    float pull(double t) const { return static_cast<float>(1.0 - std::exp(-1.0 / (t * rate()))); }

    void prepare(const volund::Setup& s) override {
        ahead_ = static_cast<int>(std::lround(p.ahead.target() * 0.001 * s.rate));
        channels_ = s.channels;
        for (int c = 0; c < channels_; ++c) line_[c] = s.buffer<float>(ahead_ + 1);
        rise_ = pull(0.005);
    }
    void reset() override {
        for (int c = 0; c < channels_; ++c) std::fill_n(line_[c], ahead_ + 1, 0.0f);
        at_ = 0;
        level_ = 0.0f;
    }
    void control() override {
        if (p.speed.changed()) fall_ = pull(seconds());
    }
    void process(volund::Block& b) override {
        for (int i = 0; i < b.frames; ++i) {
            float key = 0.0f;
            for (int c = 0; b.side != nullptr && c < b.channels; ++c) key = std::max(key, std::min(std::fabs(b.side[c][i]), 1.0f));
            level_ += (key - level_) * (key > level_ ? rise_ : fall_);
            const float down = volund::gain(-p.amount[i] * level_);
            const int next = at_ == ahead_ ? 0 : at_ + 1;  // いちばん古い音のある所
            for (int c = 0; c < b.channels; ++c) {
                line_[c][at_] = b.in[c][i];
                b.out[c][i] = line_[c][next] * down;
            }
            at_ = next;
        }
    }
    int latency() const override { return ahead_; }
    double tail() const override { return 0.0; }                 // 音は残らない
    double memory() const override { return 15.0 * seconds(); }  // 下げた量は残る
};

VOLUND_PLUGIN(KeyDuck)
```

## 6. よくある間違い

| 間違い | 出る番号 |
| --- | --- |
| 項目の書き間違い、`min` が `max` より大きい、`steps` と `unit` を一緒に書く | C01 |
| `id` の重なり、C++ の予約語、`volund.` で始まる `id` | C02 |
| コミットしたつまみの範囲・曲線・段階の順番を変えた、`volund.lock` をコミットし忘れた | C03 |
| `VOLUND_PLUGIN` を忘れた、2 回書いた、`plugin.class` と違う名前を渡した、dB でないつまみに `.gain(i)` を使った | `forge` が 4 で止まる |
| `process()` が呼ばれるたびに 1 回だけ進むものがある、左右で共有する値をチャンネルが外側のループで進めた | S01・S08 |
| 係数、時間、置き場の大きさを 48 kHz のつもりで決めた | S02 |
| `latency()` が本当の遅れと違う、`b.out` に音を書いていない | S03 |
| `tail()` が短い | S04 |
| `reset()` で消し忘れた、つまみでない値（前の設定、聴いて覚えた値）が音を決めている | S05・S09・S10・S16・S18 |
| `prepare()` の 2 回目に、前の値を使い続けた | S09 |
| 乱数や時刻で、書き出しのたびに音が変わる | S10・S18 |
| `tempo` が 0 のときに割り算をした | S11 |
| モノのときに `b.in[1]` を読んだ、`b.side` が `nullptr` か確かめずに読んだ | S12 |
| `memory()` が短い、始めてからの時間で進む揺れがある（曲の位置から計算する） | S16・S17・S18 |
| 端の値で音が大きくなりすぎる（+24 dBFS まで）、NaN が出る | P01 |
| 音声スレッドでメモリを確保した | R01 |
| `prepare()` のたびに `new` して、消していない | R05 |

検査では、「つまみの向きや効き方が `help` と違う」「音が良くない」は分からない。音の計算を `src/` の中の別のヘッダーに分けておくと、小さな `main()`（`src/` の外に置く）から数字で確かめられる。最後は、人に聴いてもらう。

## 7. 人に頼むこと

- コミットしたつまみの範囲・曲線・段階の順番を、どうしても変える（`volund check --break`。人が端末で打ち込んだときだけ通る）。
- 検査の基準をゆるめる（`volund.toml` の `[[temper.allow]]` に、`check = "P01"`・`value = 50`・`reason = "…"`。基準が数の検査だけ）。
- できたものをプラグインのフォルダへ写し、DAW で開いて、音とつまみを確かめる。

## 8. まだできないこと

- 画面。つまみは、ホストの標準の画面で動かす。`[ui]`・`[[action]]`（画面のボタン）・`[[readout]]`（測った値の表示）は、書いても動かない。
- MIDI の受け取り（`audio.midi_in`）、楽器、3 チャンネル以上、64 ビットの音、録音スイッチ（`audio.live`）、操作卓の短い名前（`param.short`）。
- つまみでない値の保存、裏で行う重い計算、大きなデータを音声スレッドへ渡す部品、乱数の部品、フィルターや FFT などの音の部品。要るものは自分で書く。
- AAX、プリセットのファイル、署名、配布、ライセンス認証（`[sign]`・`[ship]`・`[license]`）、利用者の AI とのつなぎ口（`[ai]`）。
- コマンドの `live`・`listen`・`look`・`mcp`・`seal`・`ship`・`doctor` と、`temper --record`。検査の S14・S15・P04・P05・R02〜R04・U の全部・F03〜F05。
- Windows と macOS では、まだ動かして確かめていない。macOS の AU も同じ。
