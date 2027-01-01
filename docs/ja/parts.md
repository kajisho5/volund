# 音の部品

フィルター、歪み、音量、残響、揺れ、測定の部品。`volund::dsp` にあり、使わないものはプラグインに 1 バイトも入らない。全部 Rust で、外のものを使っていない。どの OS・CPU でも、1 ビットも違わない音になる。VOLUND で作っていないプログラムからも、C・C++・Python・Swift などで使える（[仕様書](spec.md) 24 章）。

## 1. 使い方

部品は、製品の構造体の中に置く。呼び方は、どれも同じ。

| 書く関数 | すること |
| --- | --- |
| `prepare()` | `部品.prepare(s)`。置き場を受け取り、サンプルレートを覚える |
| `reset()` | `部品.reset()`。音の記憶を消す |
| `control()` | 設定を渡す。格子（32 サンプル）ごとに毎回呼んでよい。前と同じ設定なら、計算し直さない |
| `process()` | `部品.next(…)`。1 サンプルずつ通す。`c` はチャンネルの番号で、1 つの部品が左右の 2 つ分を持つ |
| `latency()`・`tail()`・`memory()` | 部品が、今の設定から自分で答える。何個か順に通すなら、`latency(&[&self.a, &self.b])` のように足す |

- 音の計算を C・C++・Zig で書く製品では、同じ部品が関数になる：`volund_ladder_new()`・`volund_ladder_set()`・`volund_ladder_run()`。使い方は[仕様書の 6.9](spec.md)。
- `reset()`・`latency()`・`tail()`・`memory()` は、`use volund::dsp::Part;` と書くと呼べる。
- 左右を一緒に渡す部品（`next([l, r])`）には、モノなら同じ音を両方に入れて、片方だけを使う。
- 揺れる部品と乱数は、`control()` で `cx` を渡す。曲の位置で決まるので、同じ所は、どこから再生しても、何度書き出しても同じ音になる。
- 揺れの速さや、こだまの間隔を動かし続けている間は、動き始めからの全部が今の音を決める。その間だけ `memory()` が伸びる。
- 録音スイッチが入っているときは、遅延のある部品も遅延 0 の作り方に替わる。

どの種類のひな形（`--template reverb` など。18 種類）も、ここの部品でできている（音のないアルペジエーターだけは別）。近いものから始めるのが早い。

繰り返すたびに暗くなる、少し歪んだこだまの例。`volund new worn-echo` が作った 2 つのファイルに上書きすれば、ビルドできる。

```toml
[plugin]
id       = "com.example.worn-echo"
name     = "Worn Echo"
version  = "0.1.0"
summary  = "繰り返すたびに暗くなる、少し歪んだこだま"
features = ["delay"]

[maker]
name = "Example Audio"
code = "Exmp"

[frame]
mix    = true
output = true

[[param]]
id      = "drive"
name    = "Drive"
help    = "こだまに入る前の歪み。上げるほど、太く詰まった音になる"
unit    = "dB"
min     = 0.0
max     = 24.0
default = 6.0

[[param]]
id      = "time"
name    = "Time"
help    = "こだまの間隔。長くするほど、ゆっくり返ってくる"
unit    = "ms"
min     = 20.0
max     = 600.0
default = 320.0
curve   = "log"

[[param]]
id      = "repeat"
name    = "Repeat"
help    = "戻す量。上げるほど、何度も繰り返す"
unit    = "%"
min     = 0.0
max     = 70.0
default = 45.0

[[param]]
id      = "tone"
name    = "Tone"
help    = "繰り返すたびに削る高さ。下げるほど、早く暗くなる"
unit    = "Hz"
min     = 800.0
max     = 20000.0
default = 5000.0
curve   = "log"
```

```rust
#![forbid(unsafe_code)]

use volund::dsp::{Bend, Echo, Part, curve, latency, memory, tail};
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct WornEcho {
    bend: Bend,
    echo: Echo,
}

impl Effect for WornEcho {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.bend.prepare(s);
        self.echo.prepare(s, 0.6); // いちばん長い間隔（秒）
    }
    fn reset(&mut self) {
        self.bend.reset();
        self.echo.reset();
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.echo.set(p.time.now() * 0.001, p.repeat.now() * 0.01, 1.0); // 左右に跳ね返る
        self.echo.tone(120.0, p.tone.now());
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let mut x = [b.input(0)[i]; 2];
            if b.channels() == 2 {
                x[1] = b.input(1)[i];
            }
            let bent = [0, 1].map(|c| self.bend.next(c, x[c] * p.drive.gain(i), curve::clip) * gain(-0.5 * p.drive.at(i))); // 上げた分の半分を戻す
            let y = self.echo.next(bent);
            (0..b.channels()).for_each(|c| b.output(c)[i] = y[c]);
        }
    }
    fn latency(&self, _: &Params) -> usize {
        latency(&[&self.bend, &self.echo])
    }
    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.bend, &self.echo])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.bend, &self.echo])
    }
}

volund::plugin!(WornEcho);
```

## 2. 高さで分ける

`q` は鋭さ。0.7 で平ら、上げると `hz` のところが盛り上がる。

| 部品 | 設定 | `next` | すること |
| --- | --- | --- | --- |
| `Filter` | `low_pass(hz, q)`・`high_pass(hz, q)`・`band_pass(hz, q)`・`notch(hz, q)`・`all_pass(hz, q)`・`bell(hz, q, db)`・`low_shelf(hz, q, db)`・`high_shelf(hz, q, db)`・`tilt(hz, db)` | `(c, x)` | 2 次のフィルター。設定を速く動かしても跳ねない。`response(hz)` は、その高さが何倍になるか（画面の曲線に使う）。`prepare()` で渡したサンプルレートでの値。続けて通すフィルターの曲線は、それぞれの値を掛け合わせたもの |
| `Pole` | `low_pass(hz)`・`high_pass(hz)`・`all_pass(hz)` | `(c, x)` | いちばん軽い、1 次のフィルター（6 dB/oct） |
| `Slope` | `low_pass(hz, 24)`・`high_pass(hz, 24)` | `(c, x)` | 急に切る。6〜96 dB/oct |
| `Ladder` | `set(hz, resonance)` | `(c, x)` | 24 dB/oct の、つまみを回して歌わせるフィルター。`resonance` は 0〜1 で、0.91 から上は鳴り続ける |
| `Split<N>` | `set(&[hz, …])` | `(c, x)` → `[f32; N]` | 音を N 個の帯（2〜6）に分ける。全部を足すと、どの高さも元の大きさに戻る |
| `Dc` | なし | `(c, x)` | 波の上下への片寄りを取る |
| `Quadrature` | なし | `(c, x)` → `(f32, f32)` | どの高さも、ちょうど 90 度ずれた 2 本の波にする |
| `Shift` | `set(cx, hz)` | `(c, x)` | 全部の高さを同じ Hz だけずらす |

## 3. 音量

`key` は、鍵にする音の大きさ（`l.abs().max(r.abs())` や、サイドチェーンの音）。返ってくる倍率を、左右の両方に掛ける。`reduction()` は今下げている量（dB）で、`b.show(…)` に渡すと窓のメーターになる（仕様書 5.4）。

| 部品 | 設定 | `next` | すること |
| --- | --- | --- | --- |
| `Compressor` | `set(threshold, ratio, knee)`・`speed(attack, release)` | `(key)` → 倍率 | 大きい音を下げる。`curve(level)` は、落ち着いたときに下げる量（dB）。`reduction()` もある |
| `Gate` | `set(threshold, margin, floor)`・`speed(attack, hold, release)` | `(key)` → 倍率 | 小さい音を消す。`margin` の分だけ低くなるまで閉じないので、境目でばたつかない。`is_open()` は、開いているか。`reduction()` もある |
| `Transient` | `set(attack, sustain)`（dB） | `(key)` → 倍率 | 音の頭と、伸びている所を、別々に上げ下げする |
| `Limiter` | `prepare(s, look_ahead)`、`set(ceiling, release)` | `([l, r])` | 決めた大きさを、1 サンプルも超えさせない。`look_ahead`（ミリ秒）が遅延になる |
| `Follower` | `set(attack, release)` | `(c, x)` → 大きさ | 音の大きさを追いかける |
| `Rms` | `prepare(s, window)`（ミリ秒） | `([l, r])` → 大きさ | 決まった長さの範囲の大きさ（RMS）。`Compressor` や `Gate` の `key` に渡すと、一瞬の山ではなく、続いている音に反応する。左右の 2 乗の平均なので、逆向きの音でも打ち消し合わない。片側だけの音は 3 dB 小さくなる。`reset()` のあとは、範囲が無音で埋まった状態から始まる |
| `Smooth` | `set(milliseconds)`、`to(goal)` | `()` | 計算で出した値を、なめらかに近づける。つまみはもうなめらかなので、要らない |

## 4. 歪み

| 部品 | 設定 | `next` | すること |
| --- | --- | --- | --- |
| `Bend` | なし | `(c, x, 曲げ方)` | 波を曲げる。遅延 1 サンプルで、にごり（折り返し）を減らす。まずこれを使う |
| `Oversample` | `prepare(s, times)`（1・2・4・8） | `(c, x, 曲げ方)` | 2〜8 倍の細かさで計算する。強く曲げるとき、フィルターなどを間に入れるときに |
| `Crush` | `set(cx, bits, hz)` | `(c, x)` | 音の細かさを落とす |

曲げ方は、`f32` を受けて `f32` を返す式なら何でもよい：`f32::tanh`、`|x| x.clamp(-1.0, 1.0)`、`curve::tube`（偶数の倍音が増える）、`curve::clip`（角を丸めた頭打ち）、`curve::tape`（なだらかに詰まる）、`curve::fold`（折り返す）、`curve::mirror`（1 オクターブ上が出る）。`Bend` に渡す式は、前の値を覚えないものにする（1 サンプルで 4 回呼ばれるため）。

## 5. 時間と響き

返ってくるのは、どれも効果の音だけ。元の音との混ぜ方は、`[frame]` の `mix` に任せる。

| 部品 | 設定 | `next` | すること |
| --- | --- | --- | --- |
| `Reverb` | `wait(ms)`・`tone(low, low_hz, high, high_hz)`・`set(cx, seconds, size, motion)` | `([l, r])` | 部屋の響き。長さ（60 dB 下がるまで）は 0.1〜60 秒。長さを変えても、響きの大きさはほとんど変わらない |
| `Echo` | `prepare(s, longest)`、`set(seconds, feedback, cross)`・`tone(low, high)` | `([l, r])` | こだま。間隔を変えても、音の高さが揺れない。`cross` が 1 で、左右に跳ね返る |
| `Delay` | `prepare(s, longest)` | `(c, x, samples)` | 音を遅らせる。小数の長さも読める。`write(c, x)` と `read(c, samples)` に分けると、何か所でも読める |
| `Chorus` | `set(cx, hz, delay, depth, feedback, voices)` | `(c, x)` | 何人かで鳴らしているように広げる。遅れを短く、戻りを大きくするとフランジャーになる |
| `Phaser` | `set(cx, hz, low, high, stages, feedback)` | `(c, x)` | 打ち消す場所をゆっくり動かす |
| `Pitch` | `set(cx, semitones)` | `(c, x)` | 音の高さを変える。声や 1 本の楽器に向く |

### 長い音をフィルターに使う

`Convolution` は、入ってくる 1 サンプルごとに、長い音を鳴らし直したように響く。部屋の録音、アンプの箱、EQ に使う。60 秒までのどんな長さでも、どんなブロックでも、この部品の遅延は 0（[設計書の 7.9](design.md)）。1 サンプルずつではなく、ブロックごとに渡す：

```rust
fn prepare(&mut self, p: &Params, s: &Setup) {
    self.room.prepare(s, 8.0, Shape::of(p), Shape::design); // 長くても 8 秒。最初の響きは、ここで作る
}
fn control(&mut self, p: &Params, cx: &Context) {
    self.room.ask(cx, Shape::of(p)); // 毎回呼ぶ。同じ形なら何もしない
}
fn process(&mut self, _: &Params, b: &mut Block) {
    self.room.run(b);
}
```

- `Shape` は、長い音を決める値を持つ自分の構造体（`Clone`・`Copy`・`PartialEq`）。値は `target()` で取る。`Shape::design` が、それを裏で `Impulse` にする（[`Job`](spec.md)、6.6）。形が変わると、切れ目なく新しい音へ移り、鳴っている響きはそのまま鳴り続ける。新しい形は、20 ミリ秒と設計にかかる時間のあとに聞こえ、長い響きの終わりのほうは、最大 1 秒ほど遅れて続く。
- `run(b)` は、ブロックの音を置き換える。`pass(c, offset, x, y)` は 1 チャンネルを `x` から `y` へ。`offset` には `b.offset()` を渡す。
- `prepare` の答えが、`latency()` にもなる。次の `prepare` まで変わらない。
- `Convolution` のある製品は、`Job` を持つので、記憶を使わない。

| `Impulse` の作り方 | 使いみち |
| --- | --- |
| `Impulse::new(sound)`、`Impulse::stereo(left, right)` | 自分で用意した音。ホストのサンプルレートで。別のレートで作った音なら、`.resample(48000.0, s.rate)` を付ける |
| `Impulse::even(rate, size, gain)` | 波の形を変えない EQ（直線位相）。`gain` は、Hz を受けて何倍にするかを返す。`Filter` の `band.response(hz)` がそのまま使える。遅延は `size` の半分 |
| `Impulse::quick(rate, size, gain)` | 同じ EQ を、遅延なしで（最小位相） |

できた音のことは、`latency()`・`len()`・`is_empty()` で分かる。`--template convolution` と `--template linear-eq` は、このまま使える製品になっている。

## 6. 左右

| 部品 | すること |
| --- | --- |
| `Widen` | `set(amount)`（0〜1）、`next([l, r])`。左右の差が小さい音を広げる。左右を足した音は変わらない |
| `to_mid_side([l, r])`・`from_mid_side([m, s])` | まん中と横に分ける、戻す |
| `width([l, r], amount)` | 広がりを変える。0 で左右が同じ、1 でそのまま |
| `pan(position)` | −1（左）〜1（右）から、左右の倍率を出す |

## 7. 揺れと乱数

| 部品 | 設定 | `next` | すること |
| --- | --- | --- | --- |
| `Lfo` | `Lfo::new(Wave::Sine)`、`run(cx, hz)` か `run_beats(cx, beats)` | `(c)` → −1〜1 | ゆっくりした揺れ。`spread` は、右を左よりどれだけ先に進めるか。形は `Wave::Sine`・`Triangle`・`Rise`・`Fall`・`Square`・`Steps`・`Drift` |
| `Random` | `Random::new(seed)`、`follow(cx)` | `(c)` → −1〜1 | 乱数 |
| `Noise` | `Noise::new(seed)`、`follow(cx)` | `white(c)`・`pink(c)` | 雑音 |

`Lfo` などを持つ構造体には `Default` を付けられないので、`impl Default` を自分で書く。自分で揺れを作るときは、`cx.grid()`（曲の頭から数えた、格子の番号）から位置を決める。

## 8. 測る

| 部品 | `next` | 答え |
| --- | --- | --- |
| `Loudness` | `([l, r])` | 耳の感じ方に合わせた大きさ（LUFS）。`control()` で `follow(cx)` を呼ぶと、どこから再生しても同じ値になる。`momentary()` は 0.4 秒、`short_term()` は 3 秒、`integrated()` は全体。モノなら、もう片方は 0 |
| `TruePeak` | `(c, x)` → 大きさ | サンプルの間にある、本当の頂点 |
| `Together` | `([l, r])` | 左右のそろい方。`now()` は 1 なら同じ音、−1 なら逆向き |
| `Fft` | `prepare(s, size)`、`forward(re, im)`・`back(re, im)` | 高さごとの強さ。`size` は 2 の累乗 |

## 9. 鍵盤で鳴らす

鍵 1 つ分の音を `Voice` として書くと、和音は `Voices` が受け持つ。`volund new my-synth --template synth` が、いちばん短い例。

| 部品 | 使い方 | すること |
| --- | --- | --- |
| `Voices<V, 16>` | `play(note)`、`touch(touch)`、`each(…)`、`next()` → 左右 | 音符を、16 個までの声に振り分けて足す。足りなければ、離された古い声から譲る。`play()` は、鳴り始めた声を返す |
| `Envelope` | `set(attack, decay, hold, release)`、`start()`・`release()`、`next()` → 0〜1、`now()` | 音の出入り。長さはミリ秒、`hold` は押している間に落ち着く高さ（0〜1） |
| `Osc` | `Osc::new(turn)`、`sine(step, bend)`・`saw(step)`・`square(step)` → −1〜1 | 回り続ける波。`step` は、高さ ÷ サンプルレート。のこぎりと四角は、角を丸めてにごりを抑える |

`Voice` に書くのは、`prepare(s)`、`start(note)`、`release()`、`next()`（左右）、`done()`（もう聞こえないか）の 5 つ。声は使い回すので、`start()` で全部を初めに戻す。

`audio.mpe = true` なら、1 音だけを曲げる、押し込む、すべらせることができる。製品の `touch()` で `Voices` の `touch(touch)` を呼び、声に 6 つ目の `touch(touch)` を書く。`start()` のすぐあとと、指が動くたびに呼ばれる。高さは、`touch.bend` を `cx.bend()` に足して決める。`touch.press` と `touch.slide` を何に使うかは自由。

つまみの値は、`control()` で `each()` から全部の声に、`note()` で `play()` が返した声に渡す。片方だけだと、格子の途中で鳴り始めた声が、前の設定のまま始まる。

## 10. 確かめた数字

VOLUND の試験（`src/tests/dsp/`）が毎回確かめている、正しさの範囲。断りがなければ 48 kHz。

| 部品 | 確かめたこと |
| --- | --- |
| 全部 | `reset()` のあとは、新しく作ったときと 1 ビットも違わない。答えた `tail()`・`memory()` より長く残らない（つまみを動かし続けている間も）。`next()` でメモリを確保しない。NaN や極端な設定でも壊れない |
| `Split` | 2〜6 個のどれでも、足すと ±0.001 dB で元の大きさ |
| `Quadrature` | 20 Hz より上で、90 度からのずれは 0.3 度まで（44.1〜192 kHz） |
| `Oversample` | 20 kHz までの大きさのずれは 0.002 dB まで。遅延は 2 倍で 39、4 倍で 45、8 倍で 47 サンプル。録音中は 0 |
| `Bend` | 小さい音は 20 kHz まで変わらない。10 kHz までのにごりは、そのまま曲げたときより 18〜29 dB 少ない（1.2 kHz と 5 kHz の音を 4 倍に持ち上げて、5 通りに曲げたとき。はじめから −100 dB より小さいものは除く） |
| `Limiter` | 決めた大きさを 1 サンプルも超えない。200 Hz を 12 dB 押し込んだときのひずみは、2 ミリ秒の先読みで −150 dB、先読みなしで −60 dB |
| `Loudness` | 放送の規格の試験（EBU Tech 3341 の 1〜5）に、±0.1 LUFS で合う |
| `TruePeak` | 誤差は 0.01 dB まで |
| `Convolution` | そのまま掛け算したものと、−125 dB かそれより小さい差（26,000 サンプルまでの 15 通りの長さ）。どんなブロックの分け方でも、音が替わる途中でも、1 ビットも違わない。正反対の音に替えても、段差が出ない |
| `Impulse::even` | 1 kHz で +12 dB の曲線と ±0.05 dB で合う（4,096 サンプル）。低い音は `size` しだい：100 Hz を +15 dB にする山（Q 1）は、4,096 サンプルで 0.75 dB、8,192 で 0.23 dB、16,384 で 0.06 dB ずれる |
| `Impulse::quick` | 同じ曲線と ±0.05 dB で合う。100 Hz の山のずれは、4,096 サンプルで 0.01 dB 未満 |
| `Impulse::resample` | 44.1・48・88.2・96・192 kHz のあいだで、19 kHz まで ±0.02 dB |
| `Reverb` | 響きの長さは、まん中の高さで、決めた秒数の 0.94〜0.98 倍。0.3〜12 秒で、響きの大きさの差は 1.5 dB まで |
