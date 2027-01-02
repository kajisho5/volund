# VOLUND で製品を作る（AI 用の説明書）

この 1 ファイルだけで、オーディオプラグインを 1 つ作れる。作れるのは、音を受けて音を返すエフェクト（モノとステレオ）の CLAP・VST3 と、Mac 用の AU。書いてあるのは今動くことだけで、まだないものは 8 章にまとめた。

製品が書くのは、次の 2 つだけ。ホストとのやりとり、つまみのなめらかさ、保存と読み込み、窓の音色の一覧、Bypass・Mix・Output は VOLUND が受け持つ。製品に音色を付けるなら、窓で保存したファイルを `presets/` に置く（`volund docs presets --lang ja`）。

- `volund.toml`：製品の情報とつまみ。つまみを足す・変えるのは、ここだけ。知らない項目はエラーになる
- `src/lib.rs`：音の処理。Rust の構造体 1 つに `Effect` を実装し、終わりに `volund::plugin!(構造体の名前);` と書く。ふつうの Rust のプロジェクトなので、`mod` で分けても、ほかのクレートを使ってもよい。動く見本は `examples/` にある

## 1. 作る順番

```bash
volund new key-duck --lang ja && cd key-duck   # ひな形を作る。中身は、動く歪みの見本
# volund.toml と src/lib.rs を、作りたいものに書き換える
volund check              # 設定を確かめ、つまみの番号を volund.lock に書く
volund forge              # ビルドする。build/ に .clap と .vst3 ができる。--install で、DAW が探す場所にも置く
volund temper             # できたものを検査する。--quick なら短い検査だけ
```

- `volund` は、`cargo install --git https://github.com/kajisho5/volund` で入る。要るのは Rust 1.91 以上。`forge --target all` で、Windows・macOS・Linux 用を、この PC だけで作れる（`--target windows macos` のようにも選べる。`build/windows/` のように分けて置く）。足りないものがあれば、入れ方を出して終了コード 3 で止まる。`volund doctor` は、足りないものを一度に探す。複数の製品を 1 つのファイルにもまとめられる（`volund docs suite`）。
- `forge` を 1 度動かせば、`cargo check`・`cargo test`・rust-analyzer も使える。`volund.toml` を変えたら、もう一度 `forge` を動かす（忘れると、コンパイルで止まる）。
- `new` は、`--template compressor` のように、作りたいものに近い種類から始められる。`eq`、`linear-eq`、`compressor`、`limiter`、`gate`、`deesser`、`multiband`、`delay`、`reverb`、`convolution`、`chorus`、`phaser`、`pitch`、`crusher`、`stereo`、`synth`。書かなければ歪み（`drive`）。名前から `id`・`name` と構造体の名前を決める。`summary`・`features`・`[frame]`・`[[param]]` は見本のものなので、必ず書き換える。
- `temper` は、公式の検査の `clap-validator` と `vst3-validator` も動かす。PATH に置くか、`VOLUND_CLAP_VALIDATOR`・`VOLUND_VST3_VALIDATOR` で場所を教える。macOS では `auval` も動かす。
- 問題には、見つかった値・正しい値・原因・直し方が付く。番号の意味と直した例は `volund explain S04`。ほかに分からないことは `volund docs hold` のように言葉で引く（この説明書・音の部品・窓の部品・設計図の書き方・仕様書が、道具の中に入っている。`volund docs` で一覧）。「未実施」は合格ではない。不合格も未実施も、理由を付けて人に伝える。基準をゆるめて通さない。
- どのコマンドにも `--json`・`--quiet`・`--lang en|ja`（書かなければ英語。`new` のひな形の文も）・`-C <フォルダ>` がある。ほかに `look --set drive=12`（画面を `build/look/` の PNG に描く。`--json` の `parts` は部品の一覧、`words` は文字の全部で、どちらも場所つき。`forge` のあとで）、`listen --set drive=12`（`forge` のあとで。試験の音を製品に通し、大きさ・歪み・周波数特性・折り返し雑音・遅延・アタックとリリースを返す。楽器には音符を弾く。音を変える前に `.clap` を写しておくと、`--compare old.clap` で違う所が分かる。`--input a.wav` で、自分の音も通せる）、`listen --file a.wav`（DAW の書き出しのような、できあがった音を測る。プチッ・音切れ・振り切れの場所が全部出る。どちらも、良し悪しは決めない）、`repeat take --record --input a.wav`（音を、それを作った状態と一緒にフォルダ `take` に残す。`repeat take` で鳴らし直すと、1 ビットも違わないかが分かる。別の PC でもできる）、`assets kick.vstpreset`（保存した音にどのファイルが要り、ここで足りないもの・中身の違うものはどれかを言う）、`gather reports/`（いくつもの環境の `build/temper/report.json` を並べて比べる）、`library`（音の部品を、VOLUND で作っていないプログラムのための C のライブラリにして `build/library/` に置く）、`check --all <フォルダ>`（製品どうしの重なりも見る）、`forge --debug`・`--clean`・`--no-window`（ゲーム用：小さくなり、音は同じ）・`--format clap`、`temper --only S01,R01`、`temper --record`（公開するときに、今のバージョンの曲と音を `tests/states/` に残す。コミットすると、次から、前の曲の音が変わったときに S14 で止まる）。
- `--json` では、標準出力が JSON だけになる。`ok`、`summary`、`problems`（`severity`・`code`・`title`・`where`・`found`・`expected`・`why`・`fix`。分からない項目は出ない）、`skipped`（未実施の理由）、`files` を読む。
- 終了コード：0 成功、1 検査に不合格、2 使い方か設定の誤り、3 道具が足りない、4 ビルドの失敗、5 人の確認が要る、130 中断。

## 2. volund.toml

| 項目 | 既定 | 決まり |
| --- | --- | --- |
| `plugin.id` | 必須 | 小文字・数字・`-` を「.」でつなぐ。128 文字まで。公開したら変えない |
| `plugin.name` | 必須 | 64 文字まで。ファイルの名前になるので、`< > : " / \ \| ? *` と、前後の空白と「.」は使えない |
| `plugin.version` | 必須 | `1.2.3` の形 |
| `plugin.kind` | `"effect"` | 今は `effect` だけ |
| `plugin.summary` | 必須 | 何をする製品か。200 文字まで |
| `plugin.features` | 必須 | 分類。次から 1 つ以上：`analyzer` `filter` `phaser` `equalizer` `de-esser` `phase-vocoder` `granular` `frequency-shifter` `pitch-shifter` `distortion` `transient-shaper` `compressor` `expander` `gate` `limiter` `flanger` `chorus` `delay` `reverb` `tremolo` `glitch` `utility` `pitch-correction` `restoration` `multi-effects` `mixing` `mastering` `synthesizer` `sampler` `drum` `drum-machine` `note-effect`。最後の 1 つは、音がまったくない。音符を受け取り、音符を出す（アルペジエーターなど）。その前の 4 つのどれかがあると、楽器（音の入力がなく、音符を受け取って鳴らす）になる。どちらにも、Mix・Auto gain・Delta・サイドチェーンは付けられない |
| `maker.name`・`maker.code` | 必須 | 作者の名前（64 文字まで）と、英数字 4 文字の印（大文字を 1 つ以上。公開したら変えない） |
| `maker.url` | なし | `https://` で始まる。255 文字まで |
| `formats.build` | `["clap", "vst3", "au"]` | 今の OS で作れないものは、理由を出して飛ばす。`"app"` を足すと、DAW なしで動くプログラムも作る（`build/app/`。仕様書 25 章） |
| `build.core`、`build.linker` | `"rust"`、`"volund"` | `core = "c"`：音の計算を、`src/lib.rs` でなく C・C++・Zig で書く。`volund new key-duck --core c`（または `cpp`・`zig`）で始め、`volund docs spec 6.9` を読む。`linker = "system"` は、C や C++ のライブラリを取り込む製品だけ。この PC の道具（Linux なら gcc）でつなぐ |
| `audio.layouts` | `["mono", "stereo"]` | 使えるチャンネル数。入力と出力は同じ数になる。`["stereo"]` なら、いつも 2 チャンネル |
| `audio.sidechain`・`audio.midi_in`・`audio.midi_out`・`audio.mpe`・`audio.pedals` | `false` | 2 つ目の入力（`b.side`）を付ける。エフェクトでも音符を受け取る（楽器には要らない）。`send()` で音符を出せる。1 音ごとに、高さ・押す強さ・すべらせを持つ。ペダルの深さと、指を離した本当の時刻を、製品に渡す |
| `[[output]]`・`[[sidechain]]` | なし | `output.id`・`output.name`：楽器の出力を 1 つ増やし、別のトラックへ出せるようにする（15 個まで）。`b.add_to(&p.snare, i, [l, r])` でそこへ、`b.add(i, [l, r])` で本線へ足す。`sidechain.id`・`sidechain.name`：`audio.sidechain = true` のほかに 1 つ増やす（3 個まで）。`b.key_both(&p.bass, i)` で読む。公開したら、最後に足すだけ |
| `audio.replay` | `true` | 重い製品では、同じ所の 2 回目から、覚えた音を返す（4 章の「記憶」）。`false` で、いつも計算する |
| `frame.mix`・`frame.output` | `false` | Mix（`volund.mix`、0〜100 %。初めは 100 %。`mix = 35` のように書けば、その値から）と、Output（`volund.output`、−24〜24 dB、初めは 0）を付ける |
| `frame.autogain`・`frame.delta` | `false` | 処理の前と後で聞こえる大きさをそろえるスイッチ（`volund.autogain`）と、処理で変わった分だけを聴くスイッチ（`volund.delta`）を付ける |

### 2.1 つまみ（`[[param]]`、1,024 個まで）

| 項目 | 既定 | 決まり |
| --- | --- | --- |
| `id` | 必須 | 英小文字で始まる、小文字・数字・`_`・「.」。64 文字まで。`volund.` で始めない。公開したら変えない |
| `name`・`help` | 必須 | 名前（32 文字まで。窓に出るので短くする。日本語も使える。切れるか、絵文字のように □ になる文字があると U04）と、何が変わるか・どんなときに使うか（200 文字まで。部品の上でマウスを休めると窓に出るので、使える文字は名前と同じ） |
| `automate` | `true` | `false` は、試し聴きのように、ホストに記録させないもの |
| `restart` | `false` | `true` は、変わったら `prepare()` からやり直すもの。遅延の長さが変わるつまみに付ける。自動化はできなくなる |
| 連続の値：`min`・`max`・`default` | 必須 | `min < max`。`default` は範囲の中 |
| `unit` | なし | 16 文字まで。`"dB"` なら Rust で `.gain(i)` が使える。`"Hz"` は 1,000 から kHz、`"ms"` は 1,000 から s で表示する |
| `curve`・`k` | `"lin"` | つまみの位置と値の関係。下の表 |
| `smooth_ms` | `20` | 急に変わったとき、この時間で、直線で新しい値に着く。0〜1000。0 なら、次の格子ですぐ変わる |
| `min_label`・`max_label` | なし | 端での表示（`"Off"` など）。32 文字まで |
| 段階の値：`steps` | 必須 | 段階の名前。2〜128 個、1 つ 32 文字まで。`default` は段階の名前で書く。連続の値の項目は書けない。`look` は、窓での見た目と動き（連続の値でも使える。全部で 27 種類。仕様書 11.1）。`"waveform"` なら、選んだ音の波形になる |

| `curve` | x（0〜1）での値 | 使いどころ | 条件 |
| --- | --- | --- | --- |
| `lin` | min + x (max − min) | dB、% | |
| `log` | min (max / min)^x | 周波数、時間 | min > 0 |
| `skew` | min + (max − min) x^k | 0 から始まる時間や量 | `k` が必要。大きいほど、小さい値が細かい |
| `symlog` | 中央が 0 で、0 の近くが細かい | 広い ± の値 | min = −max。`k` の既定は 2000 |
| `fader` | 0.25・0.5・0.75・1 で −50・−20・0・10 dB。左端は無音（Off） | 音量 | min = −100、max = 10、`unit = "dB"` |

Rust では、`id` の「.」が `_` になる（`filter.type` は `p.filter_type`）。段階のつまみは enum もできる（`FilterType`）。段階の名前は `Soft Clip` → `SoftClip`、`1/4` → `_1_4`、`-6 dB` → `Minus6DB`。できた名前は、`forge` のあとに `build/volund.rs` で確かめられる。

### 2.2 ページと番号

- `[[page]]`（`name` と、1〜8 個の `params`）は、窓のページと、ホストの操作卓に出す並び（操作卓は、今は CLAP だけ）。書かなければ、製品のつまみ、枠のつまみの順に並び、窓は入るかぎり 1 枚になる。`[ui]` は、窓の開き方を変えるときだけ書く：`ui.size`（100 % のときの大きさ。`[560, 320]` のように書く。書かなければ、部品に要る大きさ）、`ui.zoom`（利用者が変えられる範囲。`[75, 300]` %）、`ui.theme`（`"light"`、`"dark"`、OS に合わせる `"auto"`。書かなければ `"auto"`）、`ui.hidden`（窓に出さないつまみの id）。
- `[[place]]` は、窓を自分で組み立てるときに書く。1 つでも書くと、書いたものだけが窓に出る。だから `volund look --places` から始める。いまの並びのまま、全部を `build/look/places.toml` に書き出す。`place.id` は置くもの（つまみ・readout・action の id か、`volund.title`・`volund.sounds`・`volund.pages`）、`place.at` は左上（`[28, 84]`。必須）、`place.scale` は大きさ（0.5〜4）、`place.width` は名前・ボタン・幅の広いメーターの幅、`place.page` は出すページ。指で動かす曲線なら、`id` の代わりに `place.look = "eq"`（ほかに `"compressor"`・`"envelope"`）と書き、つまみを `place.bands`（`eq`）か `place.knobs` に書く。ひな形の `eq` と `compressor` に例がある。`place.look = "keyboard"` はマウスで弾く鍵盤（ひな形の `synth` に例がある）、`"compare"` は A と B の切り替え、`"file"` は `place.file` に書いたファイルを選ぶ場所。自分の部品なら、`id` の代わりに `place.own = "parts::pad"` と書く。製品の中の関数で、`Box<dyn Piece>` を返す。`place.params` が動かすつまみ、`place.readout` が聞くもの。そのまま動く例は `volund docs window 1.1`。
- `[[readout]]`（8 個まで）は、窓に出すメーター。`readout.id`・`readout.name`（32 文字まで）は必須。`readout.kind` は、`"input"`・`"output"`・`"change"`（入る音、出る音、その 2 つの違い。書くだけで動く）、`"gain-reduction"`（下げた dB。`readout.max` は目盛りの端で、既定 18）、`"value"`（既定。目盛りの端 `readout.min`・`readout.max` は既定 0・1、単位は `readout.unit`）。あとの 2 つは、`process()` の終わりに `b.show(&p.gr, self.squeeze.reduction());` のように渡す（下げた dB は、プラスの数）。`readout.look` は見せ方（88 種類。グラフ・立体・水・火・光もある。仕様書 11.1 と `volund docs looks`）。
- `[[action]]`（8 個まで）は、窓に出すボタン。`action.id`・`action.name`（32 文字まで）・`action.help` は必須。`action.look` は見た目：`"lap"`（既定）・`"ink"`・`"cut"`・`"strike"`・`"stack"`・`"curl"`・`"twang"`・`"keys"`・`"eclipse"`・`"ripple"`・`"shut"`・`"halftone"`・`"well"`。離すと決まる。`action.hold` を `true` にすると、0.9 秒押し続けて決まる（消すものに）。`control()` で毎回 `if cx.pressed(&p.learn) { … }` と聞く。続きのあるものは、`cx.show(&p.learn, 0.4)` で進み具合（0〜1）を見せる。押したことは保存されないので、結果は `cx.write(…)` でつまみに入れる。
- `[[saved]]`（8 個まで）は、つまみではないけれどプロジェクトと一緒に保存する数の列。学習したノイズの形など。`saved.id` は必須、`saved.count` は個数（1〜4096。書かなければ 1）、`saved.default` は初めの値（0）。Rust では、`p.profile.now()` が `&[f32; 64]`、`cx.keep(&p.profile, &numbers)`（`b.keep` も）で次の格子から変わり、`p.profile.changed()` で計算し直すときが分かる（プロジェクトを開いたあとも）。`reset()` のあとも残る。`saved.preset`（書かなければ false）を `true` にすると、プリセットにも入る。音色の一部のときだけ書く。出荷したら、`id` と `count` は変えない。**`[[file]]`**（8 個まで）は、利用者が窓に落とすか、窓で選ぶ WAV。`file.id`・`file.name`・`file.max_mb`（書かなければ 64。512 まで）と、`look = "file"` の `[[place]]` を書く。`p.sample.now()` は `Option<&Wave>` で、`None` なら無音にする。ボイスは `p.sample.now().cloned()` を持っておき、`wave.at(place)` で鳴らす。プロジェクトには、ファイルの場所だけが残る。完成した例は、ひな形の `sampler`。
- つまみの番号は `volund.lock` に残る。ホストはこの番号で値を覚えるので、人も AI も直さず、`volund.toml` と一緒にコミットする。コミットしたら、つまみの範囲・曲線・段階の順番は変えられない（C03）。できるのは、新しい `id` で足す、消す、段階を末尾に足す、名前・説明・初めの値・単位・`smooth_ms` を直すこと。git を使っていないフォルダでは、コミットの前でも C03 になる。まだだれにも配っていなければ、`volund.lock` を消して `volund check` をやり直す。

## 3. Rust の API

`use volund::prelude::*;` と `volund::params!();` を書く。構造体に `Default` を付け、`Effect` を実装し、`volund::plugin!(構造体の名前);` を 1 回だけ書く（形は 5 章の例）。`sin`・`exp`・`powf` などは、標準ライブラリのものをふつうに使う。中では VOLUND のものが動き、どの OS・CPU でも 1 ビットも違わない。フィルター・歪み・コンプレッサー・残響・こだま・揺れ・乱数・FFT などの部品は `volund::dsp` にある。使う前に[音の部品](parts.md)を読む。自分で書くより先に、合うものがないか探す。

**格子**：32 サンプル（`GRID`）ごとの区切り。再生中は曲の頭から、止まっているときは鳴らし始めた所から数える。つまみの変化は、次の格子の頭から効く。

| 書く関数（`p` は `&Params`） | 呼ばれるとき | すること |
| --- | --- | --- |
| `fn process(&mut self, p, b: &mut Block)`（必須） | 1〜32 サンプルごと。1 つの格子が何回かに分かれることもある | 出力を全部書く |
| `fn control(&mut self, p, cx: &Context)` | 格子の頭で 1 回。`process()` の前。`reset()` のすぐ前にも 1 回 | つまみから係数を計算する |
| `fn note(&mut self, p, cx: &Context, note: &Note)` | 音符の時刻。`process()` はそこで区切られる | `note.on` なら押された、違えば離された。`note.key`・`note.hz()`・`note.force`（0〜1）。和音は `volund::dsp::Voices` に渡す。ペダルは VOLUND が受け持つ。ベンドは `cx.bend()`（半音）。`audio.mpe` なら、`fn touch(&mut self, p, cx, touch: &Touch)` も書いて `Voices::touch()` に渡す。1 音ごとの `touch.bend`（半音。`cx.bend()` に足す）・`touch.press`（0〜1）・`touch.slide`（−1〜1）。`audio.pedals` なら、指を離した時刻に離した知らせが届く。`fn pedal(&mut self, p, cx, pedal: &Pedal)`（`pedal.kind`、`pedal.depth` は 0〜1）と `fn cut(&mut self, p, cx, cut: &Cut)` も書き、音を伸ばすのは製品がする（`volund docs spec 5.6`） |
| `fn reset(&mut self)` | `prepare()` のあと、止めた・飛んだとき、休み・Bypass・記憶から戻るとき | 音の記憶を全部、最初に戻す |
| `fn prepare(&mut self, p, s: &Setup)` | 始まる前。サンプルレートや `restart` のつまみが変わったときも | 置き場を受け取り、レートで決まるものを計算する |
| `fn latency(&self, p) -> usize` | `prepare()` のすぐあとに 1 回 | 遅延のサンプル数を返す。既定 0 |
| `fn tail(&self, p) -> f64` | `reset()` のあとと、つまみが動いたとき | 入力が止まってから、音が 80 dB 下がるまでの秒数を返す。既定 0.1 |
| `fn memory(&self, p) -> f64` | 同じころと、入力が無音のとき | 何秒前までの音が、今の音に影響するか（120 dB 下がるまで）を返す。既定は `tail()` の 1.5 倍 |
| `fn history(&self, p) -> Option<usize>` | ホストが曲の途中から始めるとき | n サンプルより前の入力が、出力を 1 ビットも変えないときだけ `Some(n)` を返す。音量（`Some(0)`）、フィードバックのない遅延線、直線位相のフィルターなど。ここでは `latency()` も数える。つまみがどこにあっても、どのテンポでも足りる、いちばん長い数にする（`p` は `restart` のつまみのためだけ）。普通のフィルター、エンベロープ、フィードバック、自前の LFO、`write()`、乱数があれば、書かない。既定は `None` |

`type Params = Params;` も必ず書く。`prepare()` と `latency()` はメインスレッドで動く。ほかは音声スレッドでも動くので、4 章の決まりを守る。つまみの型は、連続が `Range`（dB なら `Level`）、段階が `Choice<Shape>`。数は `f32`。関数へは参照で渡す。

| つまみの読み方 | 返すもの |
| --- | --- |
| `p.drive.at(i)` | この `process()` の i 番目のサンプルでの値。なめらかにつないだ途中 |
| `p.drive.gain(i)` | 同じ値をゲインに直したもの。`unit = "dB"` のつまみにだけある |
| `p.tone.now()` | 格子の頭での値。`control()` で係数を作るときに使う |
| `p.size.target()` | つまみが指している値。`prepare()`・`tail()`・`memory()` で使う |
| `p.shape == Shape::Hard`、`match p.shape.now()` | 段階 |
| `p.tone.changed()` | 前の `control()` から変わったか。動いている途中と、`reset()` のあとの最初も `true` |

| `Setup`（`s`）・`Block`（`b`）・`Context`（`cx`） | 意味 |
| --- | --- |
| `s.rate`（`f64`）・`s.channels`・`s.offline`、`b.rate()`・`cx.rate()`（`f32`） | サンプルレート、チャンネル数（1 か 2）、書き出し中か |
| `s.buffer::<f32>(n)` | n 個の置き場（`Buffer<f32>`。スライスとして使う）。0 で埋まっている |
| `b.frames()`・`b.channels()` | サンプル数（1〜32）と、チャンネル数（1 か 2） |
| `b.io(c)` | チャンネル c の入力と出力（`&[f32]` と `&mut [f32]`）。長さは `b.frames()`。片方だけなら `b.input(c)`・`b.output(c)`。左右をまとめて読む・書くなら `b.both(i)`・`b.put(i, [l, r])` |
| `b.stereo()` | 左右をまとめて：`Some(([l, r], [out_l, out_r]))`。モノなら `None` |
| `b.side(c)` | サイドチェーン。左右をまとめてなら `b.side_both(i)`。つながっていなければ `None` か無音。どちらが来るかはホスト次第なので、使うかどうかはつまみで選ばせる |
| `b.offset()` | 格子の何番目から始まるか（0〜31）。`control()` で決めた値へ格子の中で直線につなぐなら、`(b.offset() + i) / 32` の位置を使う |
| `cx.grid()` | 格子の番号。再生中は曲の頭から数える。自分で作る揺れや乱数は、ここから決める |
| `b.transport()`・`cx.transport()` | 曲の位置。`playing`、`tempo`（1 分の拍数。分からなければ 0 なので、そのときの速さも決めておく）、`beat`（曲の頭からの拍）、`bar`（今の小節の頭の拍）、`numerator`・`denominator`（分からなければ 4/4）。拍は 4 分音符で数える |
| `b.write(&p.trim, v)`・`cx.write(…)` | 製品が決めた値をつまみに入れ、ホストに記録させる。次の格子から効く。段階なら `cx.write(&p.shape, Shape::Hard)` |
| `gain(db)`；`cx.send(&note)`・`b.send(i, &note)` | dB をゲインに直す（−120〜+60 dB）。`Note::on(key, force)` か `Note::off(key)` で作った音符を出す。`note()` の中ではその音符の時刻、`process()` の中では i サンプル目。`reset()` のとき鳴っているものは、VOLUND が離す |
| `Job<In, Out>` | 長いフィルターの設計のような重い計算を、裏で行う。`prepare()` で `job.start(s, 問い, work)`、`control()` のたびに 1 回 `job.ask(cx, 問い)`。使う答えは `job.now()` で、問いの 20 ms あとに変わる。なめらかに移るには、`job.before()` が `Some` の間はそれでも計算し、`job.mix(b).at(i)`（0 → 1）で混ぜる。長い音をフィルターに使うときと直線位相の EQ は、`dsp::Convolution` がここまで全部する |

## 4. 守ること

**音声スレッド**（`process`・`control`・`reset`・`tail`・`memory`）
- メモリの確保と解放、ロック、待つこと、ファイル、文字の出力をしない。`Vec` の大きさを変える、`String`・`Box` を作る、`format!`・`println!` も確保になる。
- 大きさが決まっている置き場は、構造体の中の配列にする。レートやつまみで変わるものは、`prepare()` の中で `s.buffer::<f32>(n)` から、毎回受け取り直す。つまみの範囲を Rust から読む口はない。長さが動くディレイの置き場は、いちばん長いときの大きさを定数で書く。

**入力と出力**
- 出力は、足し込まず、`b.channels()` × `b.frames()` の全部を毎回書く。2 チャンネル、32 サンプルと決めつけない。
- 入力の NaN と ∞ は、VOLUND が 0 に直す。0 に近いごく小さい値も、0 として扱う。極端に大きい値は来る。出力に NaN か ∞ を出すと、その格子の残りは無音になり、`reset()` が呼ばれる。panic（配列の外を読んだ、など）が起きると無音になり、入れ直すまで止まる。DAW は落ちない。

**格子**
- 段階、`now()`、`transport()` は、格子の途中では変わらない。係数の計算は `control()` に置く。
- `process()` が呼ばれた回数で何かを進めない。1 サンプルごとに進めるか、`control()` で進める。
- 左右で 1 つの値を共有する（音量を追うなど）なら、サンプルを外側、チャンネルを内側のループにする。逆にすると、区切りの長さで結果が変わる。

**記憶**
- `reset()` のあとの音は、新しく作ったときとビット単位で同じにする。フィルター、ディレイ、揺れ（LFO）の位置、乱数の種、自分でなめらかにした値を、全部戻す。
- 入力とサイドチェーンの無音が `memory()` 秒続くと、VOLUND は計算を休み、音が戻ったら `reset()` から始める。
- 重い製品では、同じ所を同じ音と設定で通った 2 回目から、`process()` を呼ばずに覚えた音を返す。何かが変わったら、`reset()` してから `memory()` 秒前の音を通し直して追いつく。だから、音を決めてよいのは、入力・つまみ・`transport()`・`cx.grid()` と、`reset()` で戻るものだけ。時刻、OS の乱数、`static` な変数、`HashMap` を回る順番、OS や CPU での場合分け、ほかの 1 個との共有で音を決めない。 音符を受け取る製品と送る製品は再生の記憶を使わない。S16 と S18 は未実施。途中からの再生は S17 で確かめる。
- 無音の間も揺れを進めたいなら、`memory()` で `f64::INFINITY` を返す。入力がなくても鳴る製品（雑音、発振）は、`tail()` でこれを返す。`tail()` と `memory()` に、`latency()` の分を入れない（VOLUND が足す）。残る秒数の目安：T 秒ごとに g 倍で繰り返すなら T (1 + ln 0.0001 / ln g)（`memory()` は 0.000001）。時定数 t 秒で消えるなら 9.3 t（`memory()` は 13.9 t）。

**そのほか**
- Mix・Output・Bypass を自分で書かない。`[frame]` で選ぶ。混ぜる原音は、VOLUND が `latency()` の分だけ遅らせてそろえる。
- 音を決める値は、全部つまみにする。つまみでないものは `[[saved]]` に入れる。それ以外は保存されない。
- `write()` は、人が頼んで値が決まったときに 1 回だけ呼ぶ。頼まれていないのに書くと、公式の検査に落ちる。聴いて決める製品なら、`Off`・`On` のつまみ（`automate = false`）を作り、`Off` に戻ったときに書く。

## 5. 例：サイドチェーンで下げる

置き場、先読みの遅延、作り直すつまみ、段階、サイドチェーンを使う。`volund new key-duck` が作った 2 つのファイルに上書きすれば、ビルドできる。

```toml
[plugin]
id       = "com.example.key-duck"
name     = "Key Duck"
version  = "0.1.0"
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

```rust
//! サイドチェーンが鳴っている間、音を下げる。音を少し遅らせて、鍵の音の頭に間に合わせる
#![forbid(unsafe_code)]
use volund::prelude::*;
volund::params!(); // volund.toml から作られる。Params と、段階の型（Speed）が入っている

#[derive(Default)]
struct KeyDuck {
    line: [Buffer<f32>; 2], // 遅らせるための輪
    at: usize,
    level: f32,
    rise: f32,
    fall: f32,
}

/// 時定数 t 秒で近づくときの、1 サンプルの進み方
fn pull(t: f64, rate: f64) -> f32 {
    (1.0 - (-1.0 / (t * rate)).exp()) as f32
}
fn seconds(p: &Params) -> f64 {
    if p.speed == Speed::Fast { 0.1 } else { 0.4 }
}

impl Effect for KeyDuck {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        let ahead = (f64::from(p.ahead.target()) * 0.001 * s.rate).round() as usize;
        self.line = [s.buffer(ahead + 1), s.buffer(ahead + 1)];
        self.rise = pull(0.005, s.rate);
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        (self.at, self.level) = (0, 0.0);
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if p.speed.changed() {
            self.fall = pull(seconds(p), cx.rate().into()); // 戻りの時定数
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let mut key = 0.0_f32;
            for c in 0..b.channels() {
                key = key.max(b.side(c).map_or(0.0, |side| side[i].abs().min(1.0)));
            }
            self.level += (key - self.level) * if key > self.level { self.rise } else { self.fall };
            let down = gain(-p.amount.at(i) * self.level);
            let oldest = (self.at + 1) % self.line[0].len();
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                self.line[c][self.at] = x[i];
                y[i] = self.line[c][oldest] * down;
            }
            self.at = oldest;
        }
    }
    fn latency(&self, _: &Params) -> usize {
        self.line[0].len() - 1
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0 // 音は残らない
    }
    fn memory(&self, p: &Params) -> f64 {
        15.0 * seconds(p) // 下げた量は残る
    }
}

volund::plugin!(KeyDuck);
```

## 6. よくある間違い

| 間違い | 出る番号 |
| --- | --- |
| 項目の書き間違い、`min` が `max` より大きい、`steps` と `unit` を一緒に書く | C01 |
| `id` の重なり、Rust の予約語、`volund.` で始まる `id` | C02 |
| コミットしたつまみの範囲・曲線・段階の順番を変えた、`volund.lock` をコミットし忘れた | C03 |
| `volund::plugin!` を忘れた、2 回書いた、dB でないつまみに `.gain(i)` を使った、`volund.toml` を変えたのに `forge` でなく `cargo` で作った | コンパイルで止まる |
| `process()` が呼ばれるたびに 1 回だけ進むものがある、左右で共有する値をチャンネルが外側のループで進めた | S01・S08 |
| 係数、時間、置き場の大きさを 48 kHz のつもりで決めた | S02 |
| `latency()` が本当の遅れと違う、出力に音を書いていない、`tail()` が短い、`history()` の約束が短すぎる。`b.out()` が `None` のとき、音をどこにも出していない（`b.add_to()` を使う） | S03・S04・S23・S24 |
| `reset()` で消し忘れた、`prepare()` の 2 回目に前の値を使い続けた、つまみでない値（前の設定、聴いて覚えた値）が音を決めている | S05・S09・S10・S16・S18 |
| 乱数や時刻で、書き出しのたびに音が変わる。`tempo` が 0 のときに割り算をした | S10・S11・S18 |
| ボタンを `cx.pressed()` で聞いていない、押したあとが `process()` の回数で進む。`audio.mpe = true` なのに `touch.bend` を読まない。出す音符が `process()` の回数で決まる | S19・S20・S21 |
| モノのときに `b.io(1)` を読んだ、`b.side(c)` が `Some` かどうかで動きを変えた | S12 |
| `memory()` が短い、始めてからの時間で進む揺れがある（`cx.grid()` から計算する） | S16・S17・S18 |
| 端の値で音が大きくなりすぎる（+24 dBFS まで）、NaN が出る | P01 |
| 直したら前のバージョンの曲の音が変わった（足したつまみの既定値が、足す前と違う音になる、など）、`plugin.id` を変えた | S14・P04 |
| 音声スレッドでメモリを確保した。`Box::leak` などで、使い終わったメモリを返していない | R01・R05 |

検査では、「つまみの向きや効き方が `help` と違う」「音が良くない」は分からない。だから、全部のつまみの両端で `volund listen --json --set <id>=<値>` を動かし、`help` に書いたとおりの数字かを見る。音の計算を別の関数に分けておくと、`#[test]` も書ける。最後は、人に聴いてもらう。

## 7. 人に頼むこと

- コミットしたつまみの範囲・曲線・段階の順番を、どうしても変える（`volund check --break`）。前のバージョンの曲の音を、わざと変える（`version` を上げて `volund temper --record`）。どちらも、人が端末で打ち込んだときだけ通る。
- 検査の基準をゆるめる（`volund.toml` の `[[temper.allow]]` に、`check = "P01"`・`value = 50`・`reason = "…"`。基準が数の検査だけ）。
- DAW で開いて（`volund forge --install` が利用者のプラグインのフォルダに置き、`--uninstall` が取り除く）、音とつまみを確かめる。

## 8. まだできないこと

- HTML で書く画面（`ui.engine` は、書いても動かない）、サンプルを鳴らす音の部品（ひな形の `sampler` は、製品の中に持っている）、3 チャンネル以上、64 ビットの音、録音スイッチ（`audio.live`）、操作卓の短い名前（`param.short`）。要るものは自分で書く。
- AAX、署名、配布、ライセンス認証（`[sign]`・`[ship]`・`[license]`）、利用者の AI とのつなぎ口（`[ai]`）。コマンドの `live`・`mcp`・`seal`・`ship`。検査の S15・P05・R02〜R04・U01・U03・U05・U06・F04〜F05。
- Windows と macOS の DAW では、まだ動かして確かめていない（AU は、どこの DAW でも動かしていない）。人に渡す前に、その OS で `volund temper` をかける。
