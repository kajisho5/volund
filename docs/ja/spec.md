# VOLUND 仕様書

状態：**承認済み**（2026-12-22）　対象：最初の公開（0.x）まで
なぜそう決めたかは [設計書](design.md) に書く。ここには「どう動くか」だけを書く。数値は、出どころを書いたもの以外は設計値で、作りながら測って見直す。

## 1. 用語

| 言葉 | 意味 |
| --- | --- |
| 製品 | VOLUND で作るプラグイン 1 つ |
| 格子 | 32 サンプルごとの区切り。再生中は曲の頭から数える（7.1） |
| まとまり | 1 つのファイルにまとめた、複数の製品（13 章） |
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
  Cargo.toml         Rust のふつうのプロジェクトとして、IDE でも開ける
  src/lib.rs         音の処理
  src/parts.rs       なくてもよい。窓に置く、自分の部品（11.2）
  presets/           なくてもよい。製品に付ける音色（10 章）
  tests/states/      公開したバージョンごとの曲と、その音の指紋（15 章）
  AGENTS.md          AI 用の決まりとコマンド
  CLAUDE.md          「@AGENTS.md」の 1 行
  .gitignore
```

`--template` で、どんな製品から始めるかを選べる。どれも、そのままビルドでき、全部の検査に通る。

| 種類 | 中身 |
| --- | --- |
| `drive` | 入力を持ち上げて歪ませ、高い音を丸める。書かないときはこれ |
| `eq` | 低い音を切り、4 か所を上げ下げする |
| `linear-eq` | 波の形を変えずに、3 か所を上げ下げする（直線位相） |
| `compressor` | 大きい音を下げて、音をそろえる。サイドチェーン付き |
| `limiter` | 決めた大きさを 1 サンプルも超えさせない |
| `gate` | 鳴っていない間の雑音を消す。サイドチェーン付き |
| `deesser` | 声の「サ行」の刺さりだけを下げる |
| `multiband` | 低・中・高に分けて、別々に音をそろえる |
| `delay` | 曲の速さに合う、暗くなっていくこだま |
| `reverb` | 小さな部屋から大聖堂までの響き |
| `convolution` | 式で作った部屋の響き。録音した響きは、ここに入れる |
| `chorus` | 何人かで鳴らしているように広げる |
| `phaser` | 打ち消す場所を動かして、うねらせる |
| `pitch` | 音の高さだけを変える |
| `crusher` | 音の細かさを落とす |
| `stereo` | 左右の広がりと、低い音の置き場所を決める |
| `synth` | 鍵盤で弾くシンセ。和音、ペダル、ベンド付き |
| `drums` | 4 つの太鼓の音源。太鼓ごとに、DAW の別のトラックへ出せる（5.8） |
| `sampler` | WAV を 1 つ、鍵盤で鳴らす。利用者が窓に落とすか、窓で選ぶ（6.6） |
| `arpeggiator` | 押さえた和音を、曲の速さで 1 音ずつ弾く。音符を出し、音はない（5.7） |

表示を日本語にして作る（`--lang ja`）と、中身の説明の文も日本語になる。説明のほかは同じ。

番号の記録（`volund.lock`、4 章）は、最初の `volund check` か `volund forge` が作る。ひな形のつまみを書き換えてから番号が付くように、`new` では作らない。

`build/` は道具が作る場所で、コミットしない。VOLUND の本体も、`forge` が道具の中から `build/volund/` に書き出す。製品に入る VOLUND は、いつも道具と同じバージョンになる。

## 3. volund.toml

### 3.1 例

```toml
#:schema https://raw.githubusercontent.com/kajisho5/volund/main/schema/volund.schema.json

[plugin]
id       = "com.example.first-blade"
name     = "First Blade"
version  = "0.1.0"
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
look    = "waveform"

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
| `plugin.name` | ○ | | 1〜64 文字。ファイルの名前にも使う |
| `plugin.version` | ○ | | `1.2.3` の形 |
| `plugin.kind` | | `effect` | 今は `effect` だけ |
| `plugin.summary` | ○ | | 1 文、200 文字まで |
| `plugin.features` | ○ | | CLAP の分類を 1 つ以上。ほかの形式の分類はここから決める |
| `maker.name` | ○ | | 1〜64 文字 |
| `maker.code` | ○ | | 英数字 4 文字、大文字を 1 つ以上。AU と AAX で使う |
| `maker.url` | | | `https://` で始まる |
| `formats.build` | | `clap`・`vst3`・`au` | `aax` を足すと AAX も作る。`app` を足すと、DAW なしで動くプログラムも作る（25 章）。その OS で作れない形式は理由を出して飛ばす |
| `build.linker` | | `volund` | `volund` は、Rust に付いてくる道具でつなぐ。`system` は、この PC の道具でつなぐ。C や C++ のライブラリを取り込む製品のため（13 章） |
| `build.core` | | `rust` | 音の計算を書く言語。`c`：C・C++・Zig など、C の関数を作れる言語（6.9） |
| `audio.layouts` | | `mono`・`stereo` | 入力と出力は同じ数 |
| `audio.sidechain` | | `false` | `true` で 2 つ目の入力を付ける |
| `output.id`・`output.name` | `[[output]]` では ○ | | 楽器の出力を 1 つ増やす。15 個まで（5.8）。id の決まりは `param.id` と同じ、名前は 32 文字まで。公開したら並びを変えない |
| `sidechain.id`・`sidechain.name` | `[[sidechain]]` では ○ | | サイドチェーンを 1 つ増やす。3 個まで（5.8）。`audio.sidechain = true` のときだけ。決まりは同じ |
| `audio.midi_in` | | `false` | `true` で、エフェクトも音符を受け取る。楽器は、書かなくても受け取る（5.6） |
| `audio.midi_out` | | `false` | `true` で、製品が音符を出せる（5.7）。`note-effect` は、書かなくても出せる |
| `audio.mpe` | | `false` | `true` で、1 音ごとに、高さ・押す強さ・すべらせを持つ（5.6）。音符を受け取る製品だけ |
| `audio.pedals` | | `false` | `true` で、ペダルの動きと、指を離した本当の時刻を、製品に渡す（5.6）。音符を受け取り、音符を送らない製品だけ |
| `audio.live` | | `process` | 録音スイッチを入れたときの動き。`process` は遅延 0 で処理する。`bypass` は素通し（8.2） |
| `audio.replay` | | `true` | `false` で、記憶を使わない（8.3） |
| `frame.mix` など | | `false` | 8 章。Bypass は必ず付く。`mix` には、`true` の代わりに初めの値（0〜100）も書ける |
| `param.id` | ○ | | 小文字・数字・`_`・`.`、64 文字まで。公開後は変えない |
| `param.name`・`param.help` | ○ | | 名前は 32 文字、説明は 200 文字まで |
| `param.min`・`max`・`default` | 連続なら ○ | | 有限の数。`min < max`、既定値は範囲の中 |
| `param.steps` | 段階なら ○ | | 2〜128 個。名前が重ならない |
| `param.curve`・`k` | | `lin` | 5.1 |
| `param.unit` | | なし | 表示に使う |
| `param.min_label`・`max_label` | | なし | 端の表示（`Off`、`∞` など） |
| `param.look` | | 標準の形 | 窓での見た目と動き。使えるものは、つまみの種類で違う（11.1 の表） |
| `param.short` | | 自動 | 操作卓の短い表示。長い順に並べる |
| `param.smooth_ms` | | `20` | 0〜1000 |
| `param.automate` | | `true` | `false` は、試し聴きなどの監視用。`restart = true` のものは、いつも `false` |
| `param.restart` | | `false` | 遅延が変わる設定に付ける（7.3）。自動化はできなくなる |
| `page` | | 自動 | 1 ページ 8 個まで |
| `readout` | | なし | 窓に出すメーター。8 個まで（5.4） |
| `readout.id` | ○ | | `param.id` と同じ決まり。Rust での名前は、つまみとも重ならない |
| `readout.name` | ○ | | 1〜32 文字 |
| `readout.kind` | | `value` | `input`（入る音）、`output`（出る音）、`change`（その 2 つの違い）、`gain-reduction`（下げた dB）、`value`（製品が決めた値） |
| `readout.look` | | 標準の形 | 見せ方。使えるものは、`kind` で違う（11.1 の表） |
| `readout.unit` | | なし | `value` だけに書ける。16 文字まで |
| `readout.min`・`max` | | `0`・`1` | 目盛りの端。`value` だけに書ける。`gain-reduction` は `max` だけで、既定は `18` |
| `action` | | なし | 窓に出すボタン。8 個まで（5.5） |
| `action.id` | ○ | | `param.id` と同じ決まり。Rust での名前は、つまみとも重ならない |
| `action.name` | ○ | | 1〜32 文字 |
| `action.help` | ○ | | 1〜500 文字。押すと何が起きるか |
| `action.look` | | `lap` | 見た目と動き（11.1 の表） |
| `action.hold` | | `false` | `false` なら、押して離すと決まる。`true` なら、0.9 秒押し続けると決まる |
| `saved` | | なし | つまみではないけれど、製品と一緒に保存する数。8 個まで（6.6） |
| `saved.id` | ○ | | `param.id` と同じ決まり。Rust での名前も、つまみと重ねない。出荷したら変えない |
| `saved.count` | | `1` | 数の個数。1〜4096 の整数 |
| `saved.default` | | `0.0` | それぞれの、初めの値。有限の数 |
| `file.id` | ○ | | `param.id` と同じ決まり。利用者が窓で選ぶファイル（6.6）。出荷したら変えない |
| `file.name` | ○ | | 窓に出す名前。32 文字まで |
| `file.max_mb` | | `64` | 読むファイルの大きさの上限（MB）。1〜512 の整数 |
| `saved.preset` | | `false` | 音色の一部として、プリセットに入れるか（10.1）。`true` の行を全部合わせて 4,096 個まで |
| `ui.size` | | 自動 | 100 % のときの幅と高さ。200〜4000。部品は、入るだけ大きく、まんなかに描く。`[[place]]` があれば、置いた場所のまま |
| `ui.theme` | | `auto` | `light`、`dark`、`auto`（OS の設定に合わせる。11.5） |
| `ui.engine` | | `auto` | `auto` と `light` は軽い窓、`web` は WebView の自由な窓（11.4） |
| `ui.zoom` | | `[75, 300]` | 拡大率の下限と上限（%）。間に 100 があること |
| `ui.hidden` | | | わざと窓に出さないつまみの id。DAW からは動かせる |
| `place.id` | ○ | | 置くもの。つまみ・`[[readout]]`・`[[action]]` の id か、`volund.title`・`volund.sounds`・`volund.pages`（11.2）。`id`・`own`・`look` のどれか 1 つが要る |
| `place.own` | ○ | | 自分の部品。`parts::pad` のような、製品のコードの中の関数。`id` の代わりに書く |
| `place.look` | ○ | | 何個かのつまみを動かす曲線の `eq`・`compressor`・`envelope` か、`keyboard`・`compare`・`file`（11.2）。`id` の代わりに書く |
| `place.file` | | | `look = "file"` のとき必須。`[[file]]` の id |
| `place.bands` | | | `look = "eq"` のとき必須。1〜8 個の帯域で、1 つは `{ shape, hz, gain, q }` |
| `place.knobs` | | | `look = "compressor"` と `"envelope"` のとき必須。どのつまみが何の役か |
| `place.params` | | | `own` のとき、その部品が動かすつまみの id。16 個まで |
| `place.readout` | | | `own` のとき、その部品が聞く `[[readout]]` の id。`look = "eq"` と `"compressor"` のときは、線と一緒に見せる音。`look = "file"` のときは、今鳴っている位置 |
| `place.at` | ○ | | `[左, 上]`。100 % のときのピクセルで、0〜4000。メーターでは、名前の左上 |
| `place.scale` | | `1.0` | 何倍の大きさか。0.5〜4 |
| `place.width` | | 要るだけ | `scale` を掛ける前のピクセル。20〜4000。横に並ぶ名前、ボタン、幅の広いメーター、枠の行、曲線の `eq` と `envelope`、`keyboard`、`file` で使う。幅の広いメーターと曲線と鍵盤とファイルを選ぶ場所と `volund.sounds` は、描くものが入る幅より狭くできない。要る幅は `volund check` が知らせる |
| `place.page` | | どのページにも | `[[page]]` の `name` |
| `temper.allow` | | なし | 検査の基準をゆるめる。`check`・`value`・`reason` が必須 |
| `ai.connect` | | `true` | `false` で、利用者の AI とのつなぎ口を外す（17.3） |
| `sign`・`ship`・`license` | | なし | 19 章、20 章 |

### 3.3 細かい決まり

- 製品の名前には、ファイルの名前にできない文字（`/` や `:` など）、先頭と末尾の「.」、`con` のような Windows の機器の名前を使えない。
- `param.id` は英字で始める。`volund.` で始まるものは、共通の枠が使う。Rust では「.」を「_」に変えた名前になるので、予約語や、変えると重なるものは断る。
- 段階は、Rust の enum になる。型の名前は id から（`filter.type` → `FilterType`）、段階の名前は文字から作る（Soft Clip → `SoftClip`、1/4 → `_1_4`、-6 dB → `Minus6DB`、C# → `CSharp`）。使う文字は、数字、ラテン・ギリシャ・キリルの文字、かな、漢字、ハングル。ほかは空白と同じに扱い、何も残らなければ `Step2` のように、0 から数えた順番で呼ぶ。作った名前が重なるものと、`Params`・`Block`・`Option` など、製品のコードが使う名前になるものは断る。
- 数は、0 か、大きさが 1.2e-38〜3.4e38 のもの。音の処理に `f32` で渡すため。
- `unit` は 16 文字、段階・ページ・端の表示は 32 文字まで。`steps` を書いたら、`min`・`max`・`curve`・`unit`・`smooth_ms` などは書けない。
- 連続する値に、段階から選ぶ見た目の `look` を書くと、エラーになる。段階のある値に、そこでは使えない `look` を書いても何も起きないので、`check` が注意を出す。どちらも、使えるものを並べて見せる。
- `skew` には `k` が要る。`fader` の範囲は −100〜10 dB に決まっている。
- `page` を書かなければ、製品のもの、共通の枠のもの（Bypass を除く）の順に 8 個ずつ並べる。
- `audio-effect`・`instrument`・`mono`・`stereo` の分類は、自動で足す。
- `synthesizer`・`sampler`・`drum`・`drum-machine` のどれかを書くと、楽器になる（5.6）。エフェクトの分類とは一緒に書けない。
- `note-effect` と書くと、音符を受け取って音符を出す、音のない製品になる（5.7）。`audio-effect` や楽器の分類とは一緒に書けない。
- まだ動かない項目を書くと、`check` が注意を出す。

## 4. volund.lock

道具が作り、人は直さない。コミットしないと `check` が止める。

```toml
format = 1

[ids]
plugin      = "com.example.first-blade"
maker       = "Exmp"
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
steps = ["Off", "On"]

[[param]]
n     = 4
id    = "drive"
kind  = "range"
min   = 0.0
max   = 24.0
curve = "lin"

[[saved]]
id    = "profile"
count = 64
```

- `n` は初めて現れた順に 1 から振る。最初は「Bypass、枠で選んだもの、製品のパラメータ」の順。
- 製品から消したパラメータは `retired = true` にして残す。番号は使い回さない。
- VST3 の ID は `plugin.id` の UUID（v5）、4 文字のコードは SHA-256 から作る。AU の種類は `aufx`。出した製品の番号が変わるので、この作り方は変えない。
- **コミットした記録を守る。** コミットする前は、自由に変えられる。git を使っていないフォルダでは、手元の記録を全部守る。
- 守っている記録と、`plugin.id`・`maker.code`・`kind`・`min`・`max`・`curve`・`k`・段階の順番が変わると、`check` が C03 で止める。段階は、末尾に足すことと、名前を直すことだけ認める。
- `[[saved]]`（6.6）は、`id` と `count` を記録する。守っている記録と `count` が変わると、保存した曲の数を読めなくなるので、`check` が C03 で止める。消した行は `retired = true` にして残すので、同じ `id` が別の `count` で戻ってくることはない。名前を変えた行は、新しい行になる。
- `[[output]]` と `[[sidechain]]`（5.8）は、id の並びを記録する。守っている記録にあるものは、先頭に、同じ順で残す。違えば `check` が C03 で止める。ホストは何番目かで保存するので、保存した曲のトラックに、別の音が流れるため。
- 記録が手で直されたり、消されたりしたら、コミットしてある番号に戻して知らせる。
- マージの衝突が残っていたら止めて、公開しているほうの記録を残すように案内する。足りない番号は、次の `check` が付ける。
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
| `volund.mix` | 0〜100 % | 100（`mix = 35` のように書けば、その値） | `frame.mix` |
| `volund.output` | −24〜+24 dB | 0 | `frame.output` |
| `volund.autogain` | Off・On | Off | `frame.autogain` |
| `volund.delta` | Off・On | Off | `frame.delta` |

### 5.4 測った値（`[[readout]]`）

窓の上に並ぶメーターになる。ホストが見せるつまみの一覧には出ない。保存もされない。

| `kind` | 中身 | 製品がすること |
| --- | --- | --- |
| `input`・`output` | プラグインに入る音と、出る音（共通の枠をかけたあと） | なし。書くだけで動く |
| `change` | 入る音と、出る音の両方。前と後を比べる | なし。書くだけで動く |
| `gain-reduction` | 今、何 dB 下げているか。下げていれば、プラスの数 | `b.show(&p.gr, db)`。32 サンプルの格子の中で、いちばん大きい値が残る |
| `value` | 製品が決めた値 | `b.show(&p.name, v)`。格子の中で、最後の値が残る |

- 渡した音と値は、1 つも間引かずに窓へ届く。ピークや周波数の計算は窓の側でするので、音の処理は重くならない。窓を開いていない間は、何も写さない。
- 音声スレッドは、待つことも、メモリを確保することもない。窓が止まって読めない間に 16,384 サンプル（48 kHz で約 0.3 秒）より溜まったら、古い分から消える。
- `change` は、入る音を製品の遅れ（`latency()`）と同じサンプル数だけ待たせてから比べる。遅れるだけの製品なら、違いは 0 になる。
- 記憶（8.3）から音を返すときは、その音を計算したときの値を見せる。
- 休み（7.4）と Bypass の間、`gain-reduction` は 0、`value` は前のままになる。ホストが音を止めたら、0.1 秒で無音とみなす。
- 有限でない数を渡すと、その値は捨てる。
- `gain-reduction` があれば、CLAP のホストにも下げた量を知らせる（下書きの拡張 `clap.gain-adjustment-metering/0`）。2 つ以上あれば、いちばん初めのもの。

### 5.5 ボタン（`[[action]]`）

「聴いて決める」「消す」のように、押したときに 1 度だけ起きることに使う。Off と On のように状態が残るものは、つまみ（`steps`）にする。

```toml
[[action]]
id   = "learn"
name = "Learn"
help = "2 秒聴いて、Threshold を決める"
```

製品は、`control()` で押されたかを聞く。`cx.show()` に 0〜1 の進み具合を渡すと、ボタンの枠の上を線が回る。

```rust
if cx.pressed(&p.learn) {
    self.left = self.listen; // 聴く長さ（サンプル）
}
if self.left > 0 {
    cx.show(&p.learn, 1.0 - self.left as f32 / self.listen as f32);
}
```

- 1 回押すと、次の格子の頭の `control()` で、1 度だけ `true` になる。続けて押した分は、1 格子に 1 回ずつ、全部届く。
- 押す前に窓で動かしたつまみは、必ず一緒に届く。
- 休み（7.4）や Bypass の間と、音が始まる前に押した分は、次に計算するときに届く。
- 進み具合を渡さなければ 0 になり、線は出ない。1 まで進めてから渡すのをやめると、終わったことが見える。
- 押したことは、保存も自動化もされず、ホストにも知らせない。残したい結果は、`cx.write()`・`b.write()` でつまみに入れる（7.5）。
- 押されたら、記憶（8.3）から音を返すのをやめて、計算に戻る。製品が覚えたことで音が変わるため。
- 音声スレッドで動くので、6.5 の決まりを守る。押したときにメモリを確保しない。
- DAW が書き出しのために別の 1 個を作るときは、押したことはそちらに伝わらない。

### 5.6 楽器と音符

`plugin.features` に `synthesizer`・`sampler`・`drum`・`drum-machine` のどれかを書くと、楽器になる。音の入力はなく、音符を受け取って鳴らす。

```toml
[plugin]
features = ["synthesizer"]
```

製品は、`note()` で音符を受け取る（6.3）。和音、声の譲り合い、ペダルは、部品の `Voices` と VOLUND が受け持つ。

```rust
fn note(&mut self, p: &Params, _: &Context, note: &Note) {
    if let Some(voice) = self.voices.play(note) {
        voice.set(p); // 鳴り始めた声に、つまみの値を渡す
    }
}
```

| `Note` | 中身 |
| --- | --- |
| `key` | 鍵の番号。60 がまん中のド |
| `on` | 押されたら `true`、離されたら `false` |
| `force` | 押した強さ、離した速さ（0〜1） |
| `channel` | MIDI のチャンネル（0〜15） |
| `program` | Rust の `Program`。この音符が届いた時点の `bank` と `pending`（0〜16383）、`number`（0〜127）、一度でも音色を選んだかを表す `selected` |
| `hz()` | 音の高さ。まん中のラ（69）が 440 Hz |

CLAP の MIDI、AU の MIDI、単独アプリでは、CC0 と CC32 が次のバンクの上位と下位を決める。Program Change で初めて音色とバンクが切り替わる。同じ時刻なら受信順。発音時の値を声に記録し、離鍵はチャンネルと鍵で照合する。Bypass 中も選択を受け取る。エンジンのリセットで初期値（すべて 0、未選択）に戻る。これは演奏データなので、保存、再読込、移動の際はホストが各チャンネルの選択を音符の前に再送する。VST3 の音符だけでは選択は届かない。`audio.mpe = true` でも、選択が効くのは届いたチャンネルだけ。手全体に向けてチャンネル 1 か 16 に送られた選択は、指の音符には反映されない。

- `process()` は、音符の時刻でちょうど区切られ、`note()` はその間に呼ばれる。製品は、音符が何サンプル目かを気にしなくてよい。格子の頭と重なるときは、`control()` のあとに呼ぶ。
- 離した知らせは、押した鍵の分だけが 1 度ずつ届く。サスティンペダルを踏んでいる間に離した鍵は、ペダルを上げたときに離れたことになる。押したままの鍵がもう 1 度押されたら、先に離れたことにする。
- ピッチベンドとモジュレーションは `b.bend(i)`・`b.wheel(i)` で読む（6.2）。
- 鍵がどれか押されている間は、休み（7.4）に入らない。`tail()` は、全部の鍵を離してから 80 dB 下がるまでの長さを返す。
- 再生を止めた、曲の位置が飛んだ、Bypass を切ったときは `reset()` が呼ばれ、押していた鍵は忘れる。
- 出力は 1 つ。`[[output]]` で増やせる（5.8）。
- 共通の枠は Bypass と Output だけ。`frame.mix`・`frame.autogain`・`frame.delta` と `audio.sidechain` は、楽器には書けない。Bypass の間は無音になる。
- `audio.midi_in = true` のエフェクトは、音の入力と音符の両方を受け取る。音符が来ている間は、入力が無音でも休まない。
- 音符を受け取る製品では、記憶（8.3）をまだ使わない。

**1 音ごとの動き。** `audio.mpe = true` で、鳴っている 1 音だけの高さ・押す強さ・すべらせが変えられる。`touch()` に届く：

```rust
fn touch(&mut self, _: &Params, _: &Context, touch: &Touch) {
    self.voices.touch(touch); // その鍵のいちばん新しい声の、Voice::touch() に渡る
}
```

| `Touch` | 中身 |
| --- | --- |
| `key`・`channel` | どの音か |
| `bend` | この音をどれだけ曲げたか（半音）。全部の音にかかる `cx.bend()` に、さらに足す |
| `press` | 指が今どれだけ強く押しているか（0〜1） |
| `slide` | 鍵の上をどれだけすべらせたか（−1〜1） |

- 何もしていなければ、3 つとも 0。`Note` にも同じ 3 つがあり、音が始まる瞬間の値が入る。
- 段にならずに動く。新しい値には 5 ms で着く。`touch()` は、動いている音ごとに、格子 1 つにつき 1 回、`control()` の前に呼ばれる。離して鳴り残っている間も届く。
- 鳴り残っている音は、同じ指が次の音を始めたら、そのままにする。
- 同時に追いかけるのは 32 音まで。再生を止めた、位置が飛んだ、Bypass を切ったときは、全部 0 に戻る。

形式ごとの届き方。どれでも、音は最後の 1 ビットまで同じ：

| | CLAP | VST3 | MIDI のバイト（どの形式でも） |
| --- | --- | --- | --- |
| `bend` | 音符の表情の tuning | 音符の表情の tuning | 指 1 本のチャンネルの、ピッチベンド |
| `press` | 音符の表情の pressure | 番号 100000 の音符の表情、鍵ごとの圧力 | 鍵ごとの圧力、チャンネルの圧力 |
| `slide` | 音符の表情の brightness | 音符の表情の brightness | コントローラー 74 |

- MIDI で、指ごとに別のチャンネルを使う楽器（MPE）は、初めにそう伝えてくる。チャンネル 1 か 16 で、設定の 6 番（RPN）に、指の数を入れる。それまでは、どのチャンネルもふつうのもので、ピッチベンドは製品の全部に、2 半音の幅でかかる。
- 指のピッチベンドは 48 半音まで届く。楽器が設定の 0 番（RPN）で違う幅を伝えたら、その幅にする（96 まで）。
- VST3 では、横の動きは高さ、鍵にそった動きはすべらせ、押し込みは押す強さだと、ホストに伝える。
- まだないもの：指ごとに別のチャンネルを使うと初めに伝えてこない楽器や DAW は、ふつうの鍵盤として扱う。CLAP のホストに、MPE の MIDI が分かるとは伝えない（代わりに音符の表情が使える）。AU のホストにも伝えない。1 音ごとの音量・左右・ビブラート・expression と、VST3 のホストが音の始まりに付けられる tuning は読まない。

**ペダルそのもの。** サスティンペダルは VOLUND が受け持ち、上か下かだけを見る。もっと細かく知りたい楽器、たとえばダンパーがゆっくり下りるピアノは、`audio.pedals = true` と書く。すると、ペダルに関係なく、指が鍵を離れた時刻に `note()` が離した知らせを届け、足の動きは `pedal()` に届く：

```rust
fn pedal(&mut self, _: &Params, _: &Context, pedal: &Pedal) {
    if pedal.kind == PedalKind::Sustain {
        self.damper = pedal.depth; // 0 は上、1 はいちばん下
    }
}
fn cut(&mut self, _: &Params, _: &Context, cut: &Cut) {
    self.strings.iter_mut().filter(|s| cut.hits(s.channel, s.key)).for_each(String::silence);
}
```

| `Pedal` | 中身 |
| --- | --- |
| `kind` | `Sustain`（コントローラー 64）・`Sostenuto`（66）・`Soft`（67） |
| `depth` | 踏んだ深さ（0〜1）。MIDI の 128 段階のまま。切と入だけのペダルとして使うなら、0.5 から踏んだことにする |
| `channel` | MIDI チャンネル（0〜15） |

| `Cut` | 中身 |
| --- | --- |
| `channel`・`key` | どの音を消すか。`None` は全部。`hits(channel, key)` で、その音が当てはまるかが分かる |

- 音符と同じく、どれもサンプルちょうどの所に、届いた順で届く。離した知らせは、押した鍵の分だけが 1 度ずつ。ペダルを上げたときに、もう 1 度届くことはない。
- `pedal()` は、深さが変わったときだけ届く。コントローラーのリセット（121）では、そのチャンネルの 3 つのペダルが上がる。
- `cut()` は、オールサウンドオフ（120）と、CLAP のホストが音符を止めたとき（choke）に届く。押した鍵がなくても届くので、鳴り残りも止める。まだ押されている鍵は、そのすぐ前に離れたことになる。オールノートオフ（123）は鍵を離すだけで、`cut()` にはならない。
- 再生を止めた、位置が飛んだときは、ペダルは全部上がる。Bypass の間に動いたペダルは、また鳴り始めるときに知らせる。`reset()` のたびに、踏まれているペダルを製品に知らせ直す。
- サスティンかソステヌートを少しでも踏んでいる間は、休み（7.4）に入らない。
- CLAP（MIDI として）・VST3・AU・単独アプリのどれでも同じ。VST3 では、チャンネルごとに、隠しパラメータが 2 つ増える。
- `audio.midi_out` や `note-effect` とは、まだ一緒に使えない。

### 5.7 音符を出す

`audio.midi_out = true` で、次の楽器へ音符を出せる。`plugin.features` に `note-effect` と書くと、それだけをする製品になる。音符を受け取り、音符を出し、音はない。アルペジエーターがこれに当たる（`volund new --template arpeggiator`）。

```toml
[plugin]
features = ["note-effect"]
```

```rust
cx.send(&Note::on(60, 0.8)); // note() の中：届いた音符と同じ時刻。control() の中：格子の頭
b.send(i, &Note::off(60));   // process() の中：この呼び出しの i サンプル目
```

- `Note::on(key, force)` と `Note::off(key)` は、1 番目のチャンネルの音符を作る。`note.channel` は変えられる。届いた音符の中身も、どれでも変えられる。
- 何が鳴っているかは、VOLUND が覚えておく。鳴っている鍵をもう一度押したら、先に離す。鳴っていない鍵を離しても、何も伝えない。だから次の楽器には、押した鍵の分だけ、離した知らせが 1 度ずつ届く。
- 製品が忘れるときは、鳴っているものを VOLUND が離す。`reset()` のとき（再生が止まる、位置が飛ぶ、Bypass を入り切りする）と、値が壊れたとき、製品が panic したとき。`reset()` では、何も出さなくてよいし、出せない。
- Bypass の間は、鍵がそのまま通る（音符を受け取る製品なら）。
- 鍵盤のピッチベンド・モジュレーション・チャンネルの圧力・コントローラー 74・設定（RPN）は、そのまま次の楽器へ通す。ペダルは通さない。ペダルで伸びている鍵は、上げるまで押されていることになる（5.6）ので、音符にもう入っている。
- 出した音符が鳴っている間は、休み（7.4）に入らない。記憶（8.3）も使わない。
- 127 より上の鍵と、15 より上のチャンネルは出さない。格子 1 つに 1,024 個より多く集まったら、全部を離して、その格子の残りは出さない。
- `audio.midi_out` がないと、`send()` は、そう書いた知らせを残して製品を止める。
- `note-effect` では、`process()` が音を書いても、だれにも聞こえない。共通の枠は Bypass だけ。`frame.mix`・`frame.output`・`frame.autogain`・`frame.delta`・`audio.sidechain` は書けず、`audio-effect` や楽器の分類とも一緒に書けない。`midi_in` と `midi_out` は、書かなくても入っている。

| | CLAP | VST3 | AU |
| --- | --- | --- | --- |
| 音符 | 音符のイベント | 出力バスのイベント | ホストへの MIDI |
| ピッチベンドなど | MIDI のイベント | 出力バスの MIDI コントローラー | ホストへの MIDI |
| `note-effect` は何になるか | 音のない、音符のエフェクト | 出力が無音の楽器。VST3 には、これに当たる種類がない | 出力が無音の、MIDI の処理（`aumi`） |

- 音符をどこへ送るかは、DAW が決める。多くの DAW では、楽器のトラックの MIDI 入力に、この製品を選ぶ。
- まだないもの：1 音だけの高さ・押す強さ・すべらせは、出せない。DAW なしで動くプログラム（25 章）からは、音符を出せない。だから `note-effect` に `"app"` は使えない。

### 5.8 出力とサイドチェーンを増やす

楽器は、出力をあと 15 個まで持てる。太鼓ごとに、DAW の別のトラックへ出せる（`volund new --template drums`）。エフェクトは、サイドチェーンをあと 3 個まで持てる。

```toml
[[output]]          # 楽器だけ
id   = "snare"
name = "Snare"      # DAW に出る名前
```

```rust
for i in 0..b.frames() {
    b.add(i, self.room.next());                 // 本線
    b.add_to(&p.snare, i, self.snare.next());   // [左, 右]
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/outputs-ja-dark.svg">
  <img src="../images/figures/outputs-ja-light.svg" width="760" alt="製品が、キック・スネア・ハットを、それぞれ add_to() で鳴らす。DAW はキックとスネアの出力を開いているので、この 2 つは別々のトラックへ行く。ハットの出力は切られているので、その音は本線へ行く。消える音はない。">
</picture>

| 書き方 | すること |
| --- | --- |
| `b.add(i, [l, r])` | 本線の `i` 番目に音を足す。モノなら左だけを使う |
| `b.add_to(&p.snare, i, [l, r])` | ほかの出力に音を足す。ホストがその出力を切っていれば、本線へ足す |
| `b.out(&p.snare, c)` | ほかの出力の音（`&mut [f32]`）。ホストが切っているときと、モノのときの 2 つ目のチャンネルは `None` |
| `b.key(&p.bass, c)` | 2 つ目からのサイドチェーン（`&[f32]`）。つながっていなければ `None` |
| `b.key_both(&p.bass, i)` | その `i` 番目の左右。モノなら両方に同じ音。つながっていなければ `None` |

- `[[output]]` のある製品では、どの出力も無音から始まる。本線も同じ。だから `add()` で足すだけでよい。`b.put()` は、本線の音を置き換える。
- 多くのホストは、使う人が増やすまで、本線しか開かない。`add_to()` を使えば、消える音はない。`b.out()` を使うなら、`None` のときに音をどこへ出すかを、製品が自分で決める（検査 S24）。
- 窓の `kind = "output"` のメーター（5.4）は、全部の出力を足した音を見せる。
- 共通の枠の Output と Bypass は、全部の出力に同じように効く。値が壊れたときと、panic になったときは、全部が無音になる。
- チャンネル数は、どれも本線と同じ。違う数を頼むホストには、断る。
- 1 つ目のサイドチェーンは、今までどおり `audio.sidechain = true` で付け、`b.side(c)` で読む。`[[sidechain]]` は、2 つ目からを足す。項目は同じ `id` と `name`：

```toml
[audio]
sidechain = true

[[sidechain]]
id   = "bass"
name = "Bass"
```

- **ホストが保存するのは、名前でなく、何番目か。** 公開したら、新しいものは最後に足し、使わなくなったものも残す。並びは `volund.lock` に記録し、変わると `check` が C03 で止める。
- `[[sidechain]]` のある製品は、再生の記憶（8.3）を使わない。
- `listen`、`repeat`、前のバージョンの曲（S14）、DAW なしで動くプログラム（25 章）は、出力が 1 つのホストと同じ聞き方をする。音は全部、本線に出る。

| | CLAP | VST3 | AU |
| --- | --- | --- | --- |
| はじめ | 全部入っている | 本線だけ入っている | ホストが、出力ごとに音を取りに来る |
| 切れているとみなすとき | ホストが切ったか、音の置き場を渡さない | 同じ | ホストが、前のブロックで取りに来なかった |

AU のホストは、どの出力を取りに来るかを、先に言わない。そのため、ある出力を取り始めたとき、最初の 1 ブロックだけ、その音はまだ本線に出る。取るのをやめたときは、次の 1 ブロックの、その出力の音が聞こえない。

## 6. Rust の API

### 6.1 見本（音の処理の全部）

```rust
//! 入力を持ち上げて歪ませ、高い音を丸める。Mix・Output・Bypass は共通の枠が受け持つ

#![forbid(unsafe_code)]

use std::f32::consts::TAU;
use volund::prelude::*;

volund::params!(); // volund.toml から作られる。Params と、段階の型（Shape）が入っている

#[derive(Default)]
struct FirstBlade {
    a: f32,
    z: [f32; 2],
}

impl Effect for FirstBlade {
    type Params = Params;

    fn reset(&mut self) {
        self.z = [0.0; 2];
    }

    /// 32 サンプルごとに 1 回。係数の計算はここ
    fn control(&mut self, p: &Params, cx: &Context) {
        self.a = 1.0 - (-TAU * p.tone.now() / cx.rate()).exp();
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        let hard = p.shape == Shape::Hard;
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                let x = x[i] * p.drive.gain(i);
                let bent = if hard { x.clamp(-1.0, 1.0) } else { x.tanh() };
                self.z[c] += self.a * (bent - self.z[c]);
                y[i] = self.z[c];
            }
        }
    }
}

volund::plugin!(FirstBlade);
```

製品のコードに `unsafe` は要らない。ひな形は `#![forbid(unsafe_code)]` で始まる。

### 6.2 道具が作るコード

`forge` が、`build/volund.rs` につまみの型を作り、`volund::params!()` が取り込む。人は直さない。

```rust
pub struct Params {
    pub drive: volund::Level,
    pub tone: volund::Range,
    pub shape: volund::Choice<Shape>,
}

pub enum Shape {
    Soft,
    Hard,
}
```

単位が dB のものは `Level`、それ以外の連続する値は `Range`、段階のあるものは `Choice` になる。このあとに、番号・範囲・名前などの表が続く。`volund.toml` を変えたのに `forge` を動かしていなければ、コンパイルで止まる。

| 書き方 | 返すもの |
| --- | --- |
| `p.drive.at(i)` | この区切りの i 番目の値。なめらかにつないだ途中の値。`i` は 0 から `frames() - 1` まで |
| `p.drive.gain(i)` | 同じ値をゲインに直したもの。`gain(p.drive.at(i))` より速い。`unit = "dB"` のパラメータだけにある（ほかで使うとコンパイルエラー） |
| `p.tone.now()` | この格子の頭での値（途中の値） |
| `p.tone.target()` | つまみが指している値 |
| `p.shape == Shape::Hard`、`p.shape.now()` | 今の段階。格子の途中では変わらない |
| `p.drive.changed()` | 前の `control()` から変わったか |

ほかに、製品の中で使えるもの（`cx` は `control()`、`b` は `process()` が受け取る）：

| 書き方 | すること |
| --- | --- |
| `cx.rate()`・`b.rate()` | サンプルレート（`f32`） |
| `cx.transport()`・`b.transport()` | 曲の速さと位置。格子の頭での値。ホストが教えないものは 0（拍子は 4/4） |
| `cx.grid()` | 今の格子の番号。再生中は曲の頭から数え、止まっている間は、音を流し始めてから数える。揺れや乱数をここから決めると、同じ所は、どこから再生しても同じ音になる |
| `cx.write(&p.drive, v)`・`b.write(…)` | 製品が自分で値を決め、ホストに記録させる（学習ボタンなど。7.5） |
| `cx.keep(&p.profile, &numbers)`・`b.keep(…)` | つまみではないけれど製品と一緒に保存する数を変える（`[[saved]]`。6.6） |
| `b.show(&p.gr, v)`・`cx.show(…)` | 測った値を、窓のメーターへ渡す（5.4）。ボタンなら、進み具合を 0〜1 で渡す |
| `cx.pressed(&p.learn)` | 窓のボタンが押されたか（5.5） |
| `b.bend(i)`・`cx.bend()` | ピッチベンド。半音で −2〜+2（5.6） |
| `b.wheel(i)`・`cx.wheel()` | モジュレーションホイール。0〜1 |
| `cx.send(&note)`・`b.send(i, &note)` | 音符を出す（`audio.midi_out`。5.7） |
| `gain(dB)` | dB をゲインにする。−120〜+60 dB で誤差は 1/100 万未満（実測） |

### 6.3 製品が書く関数

`type Params = Params;` と `process()` だけが必須。`p` は、どれも `&Params`。

| 関数 | 呼ばれるとき | スレッド |
| --- | --- | --- |
| `prepare(&mut self, p, s: &Setup)` | 音が始まる前。サンプルレートなどが決まったとき。音の記憶の置き場もここで受け取る。このあと、必ず `reset()` が呼ばれる | メイン |
| `reset(&mut self)` | `prepare()` のあと、止めたとき、飛んだとき、休み（7.4）や記憶（8.3）から戻るとき。音の記憶を全部消し、新しく作ったときと同じにする | 音声。`prepare()` のあとはメイン |
| `control(&mut self, p, cx: &Context)` | 格子の頭で 1 回。ほかに、`reset()` のすぐ前にも 1 回呼ぶ（壊れた値のあとと、記憶から戻るときは、呼ばないことがある）。`tail()` と `memory()` が、初めから今の設定で答えられるようにするため | 音声。`prepare()` のあとはメイン |
| `note(&mut self, p, cx: &Context, note: &Note)` | 音符が届いた時刻（5.6）。既定では何もしない | 音声 |
| `touch(&mut self, p, cx: &Context, touch: &Touch)` | 指が鍵の上で動いたとき（`audio.mpe`、5.6）。音ごとに、格子 1 つにつき多くて 1 回、`control()` の前。書かなければ何もしない | 音声 |
| `pedal(&mut self, p, cx: &Context, pedal: &Pedal)` | ペダルが動いたとき（`audio.pedals`、5.6）。その時刻に、音符と届いた順で呼ぶ。`reset()` のすぐあとにも、踏まれているペダルの分だけ呼ぶ。書かなければ何もしない | 音声 |
| `cut(&mut self, p, cx: &Context, cut: &Cut)` | すぐに音を消すよう言われたとき（`audio.pedals`、5.6）。書かなければ何もしない | 音声 |
| `process(&mut self, p, b: &mut Block)` | 格子の中を 1 回以上。`frames()` は 1〜32 | 音声 |
| `latency(&self, p) -> usize` | `prepare()` のあと。サンプル数を返す。既定は 0 | メイン |
| `tail(&self, p) -> f64` | 入力が止まってから（楽器では、全部の鍵を離してから）80 dB 下がるまでの秒数を返す。既定は 0.1。ずっと続くなら `f64::INFINITY` | 音声。`prepare()` のあとはメイン |
| `memory(&self, p) -> f64` | 何秒前までの音が、今の音に影響するか（−120 dB まで）。既定は `tail()` の 1.5 倍。つまみで変わってもよい | 音声 |
| `history(&self, p) -> Option<usize>` | 何サンプル前までの入力が、今の音を 1 ビットでも変えうるか。`latency()` も入れる（8.4）。鳴らしている間につまみをどこへ動かしても、どのテンポでも成り立つ数、つまりいちばん長い数を返す。`p` は、再起動が要るつまみのためのもの。既定は `None` で、約束しない | メイン |

`Setup` の中身：

| 名前 | 意味 |
| --- | --- |
| `rate`・`channels` | サンプルレートとチャンネル数 |
| `offline` | 書き出し中か |
| `live` | 録音スイッチが入っているか。`true` のとき、`latency()` は 0 を返す |
| `buffer::<T>(n)` | 音の記憶の置き場（`Buffer<T>`。スライスとして使う）。0 で始まる。触るまでメモリを使わない。足りなければ `prepare()` はそこで終わり、ホストには「始められない」と伝わる |

`Block` の中身：

| 名前 | 意味 |
| --- | --- |
| `frames()`・`channels()` | 長さ（1〜32）とチャンネル数（1 か 2） |
| `io(c)` | チャンネル `c` の入力と出力。長さはどちらも `frames()` で、必ず別の場所。片方だけなら `input(c)`・`output(c)` |
| `both(i)`・`put(i, [l, r])` | `i` 番目の左右を、まとめて読む・書く。左右を一緒に渡す音の部品のために。モノなら、読むときは同じ音が両方に入り、書くときは左だけを使う |
| `stereo()` | 左右の入力と出力をまとめて。モノなら `None` |
| `side(c)` | サイドチェーン。付けていない、またはホストが切っていれば `None`。数は `channels()` にそろえて渡す：主がステレオで鍵がモノなら同じ音を両方に、主がモノで鍵がステレオなら左右の平均。2 つ以上なら 5.8 |
| `side_both(i)` | サイドチェーンの `i` 番目の左右。つながっていなければ `None` |
| `offset()` | 格子の何番目から始まるか（0〜31）。1 つの格子は、ホストのブロックの切れ目で分かれて届く。`control()` で決めた値を格子の中で直線につなぐなら、`(offset() + i) / 32` の位置を使う |

- 何もつないでいなくても、`None` でなく無音を渡すホストがある。外の鍵を使う製品には、使うかどうかのつまみを付ける。`None` なら自分の音に切り替える、という作りは、そういうホストでは何も効かない（検査 S12 が見つける）。
- 入力がなくても鳴る製品は、`tail()` で `f64::INFINITY` を返す。返さないと、無音のときに休む（7.4）。
- `tail()` は、`prepare()`・`reset()` のあとと、つまみかテンポが変わった格子の頭で読む。
- `latency()` が 10 秒を超える製品は、始めない。

### 6.4 panic とコンパイラの指定

配列の外を読むような間違いは、Rust では panic になる。

| 起きたこと | VOLUND がすること |
| --- | --- |
| 作るとき・`prepare()` の panic、メモリ不足 | 受け止めて、ホストに「作れない」「始められない」と伝える。理由を残す |
| 音の計算の途中の panic | 受け止めて無音にし、止める。ホストで入れ直すと、また鳴る。DAW は落とさない。`temper` は、起きた行と理由を出す |
| `panic = "abort"` と書いた | コンパイルエラーにする。受け止められず、DAW ごと落ちるため |

### 6.5 スレッドの決まり

- 音声スレッドの関数では、メモリの確保・解放、ロック、ファイル、文字の出力をしない。検査 R01・R02 が見る。
- `prepare()` は音声スレッドの関数と同時には呼ばれない。
- 音の記憶は、`buffer` で受け取った場所か、構造体の中の数と配列に置く。`Vec` を使うなら、大きさは `prepare()` で決める。
- `reset()` のあとに、過ぎた音をもう一度渡されることがある（8.3）。時計や、ほかの 1 個と分け合う変数で音を決めない。
- 保存と読み込みは、音を止めずにメインスレッドで行う。だから、音の処理が持つデータは次の部品で受け渡す。

### 6.6 受け渡しの部品

楽器の例 [Library Player](../../examples/gm/sampler/README.ja.md) では、別のツール `shelf` で SF2 や WAV を登録する。準備のときに最大 128 個を読み、`Use slot` を押すと `[[saved]]` に選んだ音源の識別値を記録する。音を出す間はファイルを開かない。

SF2 の初回の読み出し位置はループの途中にも置ける。ループの先頭は元の波形の中に保ち、終端の範囲を調べる。鍵ごとの音程差は楽器の値と音色の補正を足してから 0〜1200 セントに収める。

`Job<In, Out>` は、つまみが動いたときに長いフィルターを設計するような、重い計算を裏で行う。`In` は問い（答えを決める値。`Copy` と `PartialEq`）、`Out` は答えで、大きさは自由。

```rust
#[derive(Default)]
struct Sample { kernel: Job<Shape, Vec<f32>>, /* … */ }

fn prepare(&mut self, p: &Params, s: &Setup) {
    self.kernel.start(s, Shape::of(p), |shape| shape.design());
}
fn control(&mut self, p: &Params, cx: &Context) {
    self.kernel.ask(cx, Shape::of(p)); // control() のたびに 1 回。同じ問いなら何もしない
}
fn process(&mut self, _: &Params, b: &mut Block) {
    let (new, old, mix) = (self.kernel.now(), self.kernel.before(), self.kernel.mix(b));
    // new で y を計算する。old があれば old でも計算して移る：old + (y - old) * mix.at(i)
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/job-ja-dark.svg">
  <img alt="重い計算は裏で行い、答えは 20 ms あとに届き、20 ms かけて移る" src="../images/figures/job-ja-light.svg">
</picture>

| 項目 | 決まり |
| --- | --- |
| 初めの答え | `start()` が、`prepare()` の中ですぐ計算する。だから、いつも答えがある |
| 答えが届くとき | 問いから 20 ms あと（格子の数で数える）。計算がもっと長ければ、終わったあとの最初の `ask()`。そのとき `ask()` が `true` を返す |
| その間に来た問い | 計算するのは 1 度に 1 つ。終わったら、いちばん新しい問いを次に計算する。途中のものは飛ばす |
| 移り方 | `mix(b)` は 20 ms かけて 0 から 1 へまっすぐ進む。終わると `before()` は `None`。つまみが動き続ける間は、1 つの移りが終わると同時に次が始まる |
| 書き出し中 | 届くはずのときに、答えが出るまで待つ。だから、いつも 20 ms あとに届き、結果が毎回同じになる。`temper` も待つ |
| `reset()` のあと | 書き出し中は、そのときの問いの答えがすぐ届く。再生中は、手元にある答えで始まる |
| 音声スレッド | 待たない。メモリの確保も解放もしない。古い答えは裏で捨てる |
| 裏 | `Job` 1 つにスレッド 1 本。問いがない間は眠っている。製品が終わるときと始め直すときは、計算中の答えだけ終わらせ、それをメインスレッドが待つ |
| `work` | 同じ問いには同じ答えを返す。メモリを確保してよく、自分の作業場所を持ってよい。panic したら、`process()` の中の panic と同じように製品が止まる |
| 2 回目の記憶 | `Job` のある製品は使わない（8.3）。答えがいつ届くかは、音だけでは決まらないため |

`[[saved]]` は、つまみではないけれど、製品と一緒に保存する数の列。たとえば、Learn ボタンで聴き取ったノイズの形。8 個まで、1 個に 4,096 の数まで。

```toml
[[saved]]
id = "profile"
count = 64
default = 0.0
```

```rust
fn control(&mut self, p: &Params, cx: &Context) {
    if self.has_heard_enough {
        cx.keep(&p.profile, &self.heard); // &[f32; 64]
    }
    if p.profile.changed() {
        self.design(p.profile.now());
    }
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/saved-ja-dark.svg">
  <img alt="製品が覚えた数は次の格子から使え、プロジェクトに入る。開いたプロジェクトや選んだ音色の数も、次の格子から使える" src="../images/figures/saved-ja-light.svg">
</picture>

| 項目 | 決まり |
| --- | --- |
| 読む | `p.profile.now()` は `&[f32; 64]`。格子の途中では変わらない。`prepare()` の中でも読める |
| `p.profile.changed()` | 前の `control()` のときと数が違うか。製品が覚えたときと、プロジェクトを開いたとき。`reset()` のあとの最初も `true` |
| 書く | `cx.keep(&p.profile, &numbers)`。`process()` の中では `b.keep(…)`。次の格子から効く。1 つの格子で何度も呼んだら、最後のものになる |
| NaN と ∞ | その数は、前のまま |
| `reset()`、停止、サンプルレートの変更 | つまみの値と同じで、数は残る |
| プロジェクトを開く | つまみと一緒に変わる。ちょうどそのとき製品が覚えようとしていた数は捨てる |
| 新しいバージョンで `count` を変えたり（`volund check --break` のあとだけ。4 章）、行を増やしたりしたとき | その `id` の数は既定値になる。もう製品にない `id` は読み飛ばす |
| 音色を選ぶ（10 章） | `preset = true` の行だけが、次の格子から変わる。ちょうどそのとき製品がその行に覚えようとしていた数は捨てる。つまみは、手で回したときと同じように滑らかに動く。つまみはホストを通って届くので、数より 1 ブロックほど早いことも遅いこともある |
| ホストへの知らせ | プロジェクトが変わったことになり、閉じる前に保存するか聞かれる（CLAP は `mark_dirty`、VST3 は `setDirty`。AU には、知らせる口がない） |
| プリセット | `preset = true` の行だけが入る（10.1）。楽器がどの録音を鳴らすかのように、音色の一部になるものに書く。ある録音のノイズのように、曲のほうに属するものには書かない。書くと、音色を選んだときに消えてしまう |
| 自動化・取り消し | 入らない。利用者が見る・記録する・回す値は、つまみと `write()` にする |
| 音声スレッド | 待たない。メモリの確保も解放もしない |
| 2 回目の記憶 | `[[saved]]` のある製品は使わない（8.3） |

`[[file]]` は、使う人が窓で選ぶファイル。サンプラーが鳴らす録音や、IR など。8 個まで。選ぶ場所はほかにないので、それぞれに `look = "file"` の `[[place]]`（11.2）が要る。

```toml
[[file]]
id     = "sample"
name   = "Sample"
max_mb = 64

[[place]]
look = "file"
file = "sample"
at   = [28, 62]
```

```rust
fn note(&mut self, p: &Params, cx: &Context, note: &Note) {
    if let Some(key) = self.keys.play(note) {
        key.wave = p.sample.now().cloned(); // 同じ録音を指すだけで、中身は写さない
    }
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/files-ja-dark.svg">
  <img src="../images/figures/files-ja-light.svg" width="760" alt="プロジェクトがファイルについて持つのは、場所と長さと SHA-256。音の裏のスレッドがファイルを読み、比べる。中身が同じなら、波形が出て鳴る。中身が違えば、使うと決めるまで無音。なければ、場所を教えるまで無音。もう鳴っている音は、始めの録音のまま鳴り終わる">
</picture>

| 項目 | 決まり |
| --- | --- |
| 読めるもの | 1 か 2 チャンネルの WAV。16・24・32 ビットの整数か、32・64 ビットの浮動小数。大きさは `max_mb` まで。ほかは断り、窓に理由を出す |
| 読み方 | `p.sample.now()` は `Option<&Wave>`。選んでいないとき、見つからない・中身が変わった・読めないときは `None`。別のファイルを読んでいる間は、前のもののまま。別のプロジェクトを開いたあとは、読み終わるまで `None`。格子の途中では変わらない。`prepare()` でも読める |
| `p.sample.changed()` | 前の `control()` のときと違うファイルか。`reset()` のあとの 1 回目も `true` |
| `Wave` | `rate()` は録音のサンプルレート。ホストのものと違うことがあり、VOLUND は変換しない。`len()`・`channels()`・`channel(c)` でサンプルを読み、`at(place)` で、サンプルとサンプルの間の左右の値を得る。録音よりずっと高い音で鳴らしても、高い成分は削らない |
| 持っておく | `cloned()` はほとんど時間がかからず、音声スレッドでも使える。ボイスが持っておけば、始めの録音のまま鳴り終わる。鳴り終わったら手放す |
| プロジェクトに入るもの | ファイルの場所と、長さと、SHA-256。**音そのものは入らない**。プロジェクトを別のパソコンへ移すときは、ファイルも一緒に持っていく |
| ファイルが見つからない | 無音にして、窓で知らせる。新しい場所で選び直せば、元に戻る |
| 保存したときと中身が違う | 「Use it anyway」を押すか、ほかのものを選ぶまで無音 |
| プロジェクトを開いたとき | 全部のファイルを読み終えてから音が始まる。だから書き出した音に、最初のサンプルから入る。もう音が動いているときは、読み終わるまで無音 |
| ホストへの知らせ | ファイルを選ぶと、プロジェクトが変わったことになる。読み終わる前に保存していたら、読み終わったときにも知らせる（CLAP の `mark_dirty`、VST3 の `setDirty`。AU には伝える方法がない） |
| 新しいバージョンで `id` を変えた | ファイルは `id` で探し、`volund.lock` には記録しない。変えると、開いたプロジェクトでは、選んでいない状態になる |
| プリセット・A と B・取り消し | ファイルは入らない。音色を選んでも、ファイルはそのまま |
| 音声スレッド | ファイルを待たない。ファイルのメモリを解放することもない |
| 2 回目の記憶 | `[[file]]` のある製品は使わない（8.3） |
| `volund temper`・`volund listen` | 聞こえる音が出るように、どのファイルにも検査用の録音（真ん中のド、4 秒）を入れる |
| 別の言語で書いた音 | まだ使えない。`volund check` が止める |

### 6.7 計算の関数

`sin`・`exp`・`powf` など、f32 と f64 の関数は、標準ライブラリのものをふつうに使う。中では、OS のものではなく、VOLUND のものが動く。どの OS・CPU でも、答えは 1 ビットも違わない。

| 関数 | 答え |
| --- | --- |
| f32 の `sin`・`cos`・`tan`・`asin`・`acos`・`atan`・`sinh`・`cosh`・`tanh`・`exp`・`exp2`・`exp_m1`・`ln`・`log2`・`log10`・`ln_1p`・`cbrt`・`hypot`・`mul_add`、10 の x 乗 | 数学の答えに、いちばん近い値 |
| f32 の `powf`・`atan2` | 同じ。ただし、入力の組が多すぎて、全部は確かめていない（乱数の 1 億組で、違いは 0） |
| f64 の、同じ名前の関数 | いちばん近い値か、その隣 |
| `powi` と、−64〜64 の整数の `powf` | かけ算の繰り返し。`x * x * x`・`x.powi(3)`・`x.powf(3.0)` は、どれも同じ答え |
| `asinh`・`acosh`・`atanh`・`log`（底を選ぶもの） | Rust のバージョンによっては、標準ライブラリの式で計算した値になる。最後の桁は、数学の答えと違うことがある |

- 違いが残るのは、0 の符号、NaN の中身、f32 のふつうの数の最小（約 1.2 × 10 の −38 乗）より小さい数だけ。どれも音には出ない。
- Rust のバージョンを変えると、標準ライブラリの式が変わって、最後の桁が変わることがある。
- 製品のコードがこれを壊すのは、CPU ごとの近似の命令（`std::arch`）、`HashMap` を回る順番、OS や CPU での場合分け、時刻などで音を決めたとき。
- `forge` は、VOLUND にない計算の関数を C の名前で直接呼ぶ製品を、つながずに止める。`build.linker = "system"` のときは止まらず、OS のものが使われる。

### 6.8 音の部品

`volund::dsp`。フィルター、歪み、音量、残響、揺れ、測定の部品。一覧と使い方と、確かめた数字は、[音の部品](parts.md)にある。使うかどうかは自由で、使わないものはプラグインに入らない。

| 約束 | 中身 |
| --- | --- |
| 形 | 製品の構造体に置き、`prepare()`・`reset()`・設定・`next()` で使う。1 つが左右 2 チャンネル分を持つ |
| `trait Part` | どの部品も、`reset()`・`latency()`・`tail()`・`memory()` を持つ。後の 3 つは、今の設定から計算した答えで、6.3 の関数からそのまま返せる |
| 確保 | メモリは `prepare()` で受け取り、ほかでは確保しない |
| 位置 | 揺れと乱数は `cx.grid()` から決める。同じ所は、いつも同じ音になる |
| 録音スイッチ | `Setup::live` のとき、`latency()` は 0 になる（8.2） |
| 端の値 | 設定は範囲に入れてから使う。NaN は、いちばん小さい値とみなす |

### 6.9 ほかの言語で書いた音の計算

音の計算は、C の関数を作れる言語なら何でも書ける：C・C++・Zig など。VOLUND のほうは変わらない。つまみ・保存・Bypass・窓・形式・検査に、その言語のコードは要らない。

`volund new 名前 --core c`（または `cpp`・`zig`）が、始めるための製品を作る。Rust の製品と違うのは 4 か所：

| ファイル | 中身 |
| --- | --- |
| `volund.toml` | `[build]` に `core = "c"` |
| `src/lib.rs` | 1 行だけ：`volund::core!();`。`volund::params!()` と `volund::plugin!()` の代わり |
| `src/core.c` | 音の計算 |
| `build.rs` | その言語のコンパイラを動かす。Cargo が、製品の前に実行する。自由に変えてよい：ファイルを増やす、指定を変える、別の所で作ったライブラリを使う |

`forge` は、`volund.toml` から `build/core.h` を作る。下の型と、パラメータと `[[saved]]` ごとに 1 つずつのメンバーを持つ `core_params` が入っている。人は直さない。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/core-ja-dark.svg">
  <img src="../images/figures/core-ja-light.svg" width="760" alt="volund.toml から、ほかの言語が読む core.h と、VOLUND が読む volund.rs ができる。どちらにも同じ番号が入る。音は VOLUND を通り、あなたの関数へ渡る。番号が違えば、始まらずに理由を知らせる">
</picture>


```c
#include "../build/core.h"
#include <math.h>
#include <stdlib.h>

struct core {
    float a, z[2];
};

static core *create(void) {
    return calloc(1, sizeof(core));
}
static void destroy(core *it) {
    free(it);
}
static void reset(core *it) {
    it->z[0] = it->z[1] = 0.0f;
}

/* 32 サンプルに 1 回。係数はここで計算する */
static void control(core *it, const core_params *p, const volund_context *cx) {
    it->a = 1.0f - expf(-6.2831853f * p->tone.now / cx->rate);
}

static void process(core *it, const core_params *p, const volund_block *b) {
    const bool hard = p->shape.step == SHAPE_HARD;
    for (uint32_t c = 0; c < b->channels; c++) {
        for (uint32_t i = 0; i < b->frames; i++) {
            const float x = b->input[c][i] * p->drive.gain[i];
            const float bent = hard ? fminf(fmaxf(x, -1.0f), 1.0f) : tanhf(x);
            it->z[c] += it->a * (bent - it->z[c]);
            b->output[c][i] = it->z[c];
        }
    }
}

const volund_core *volund_core_entry(void) {
    static const volund_core table = {
        .header = VOLUND_HEADER,
        .create = create,
        .destroy = destroy,
        .reset = reset,
        .control = control,
        .process = process,
    };
    return &table;
}
```

`volund_core_entry()` が、書いた関数の表を返す。関数は 6.3 と同じもので、呼ばれる時もスレッドも同じ。必ず要るのは `header`・`create`・`destroy`・`process`。書かなかったものは NULL になり、6.3 の表の既定のとおりに動く。

| 関数 | Rust と違うところ |
| --- | --- |
| `create()`、`destroy(it)` | 状態を作る、片付ける。`create()` が NULL を返すと、メモリが足りないという意味 |
| `prepare(it, p, s)` | メモリの確保はここでする。`false` は、メモリが足りないという意味 |
| `reset`、`control`、`note`、`touch`、`pedal`、`cut`、`process`、`latency`、`tail`、`memory` | 同じ |

| 書き方 | 中身 |
| --- | --- |
| `p->drive.at[i]`、`p->drive.gain[i]` | サンプル `i` での値。`process()` の中だけ。`gain` は、`unit = "dB"` でなければ NULL |
| `p->tone.now`、`p->tone.target`、`p->tone.changed` | 6.2 と同じ |
| `p->shape.step == SHAPE_HARD` | 今の段階。名前に ASCII の英数字がない段階は、番号になる：`SHAPE_2` |
| `b->input[c][i]`、`b->output[c][i]`、`b->side[c]` | 入力・出力・サイドチェーン。ないチャンネルと、何もつながっていないサイドチェーンは NULL |
| `volund_add(b, i, l, r)`、`volund_add_to(b, OUTPUT_SNARE, i, l, r)` | 本線、またはほかの出力に音を足す（5.8） |
| `volund_output(b, OUTPUT_SNARE, c)`、`volund_key(b, SIDECHAIN_BASS, c)` | ほかの出力の音と、2 つ目からのサイドチェーンの音（5.8）。Rust で `None` のときは NULL |
| `b->frames`、`b->channels`、`b->offset`、`b->cx` | 6.3 と同じ |
| `volund_transport_of(cx)`、`volund_grid_of(cx)`、`volund_bend_of(cx, i)`、`volund_wheel_of(cx, i)` | 6.2 と同じ |
| `volund_show(cx, SHOW_GR, x)` | 窓のメーターに出す値（5.4） |
| `volund_pressed(cx, BUTTON_LEARN)`、`volund_progress(cx, BUTTON_LEARN, x)` | 窓のボタン（5.5） |
| `volund_write(cx, &p->drive, x)` | 製品が自分で値を決める（7.5） |
| `volund_send(cx, &note)`, `volund_send_at(b, i, &note)` | 音符を出す（5.7）。`on`・`key`・`channel`・`force` を使う。2 つ目は、ブロックの `i` サンプル目に |
| `p->profile.now[k]`、`p->profile.changed`、`PROFILE_COUNT` | `[[saved]]` の数（6.6）：今の値、変わったか、いくつあるか |
| `volund_keep(cx, &p->profile, x)` | 全部を書き換える。`x` は `PROFILE_COUNT` 個の数を指す |

- Rust ならコンパイラが守ることを、ここでは書く人が守る。メモリの外を読むと、DAW ごと落ちることがある。C++ の例外を、関数の外に出してはいけない。
- `it` は、別のスレッドへ移ることがある。同時に使うのは、いつも 1 本だけ。
- `sinf`・`expf`・`powf` などの計算の関数（6.7）は、VOLUND のものが使われる。だから、C でも C++ でも Rust でも、どの OS でも同じ音になる。これは `build.linker = "volund"` のとき。Zig の標準ライブラリのように、言語が自分で持っている計算は、この約束の外。
- `volund_core` の初めには、コンパイルに使ったヘッダーの番号が入る。`volund.toml` を変えたのに計算の側をコンパイルし直していないときは、違うつまみを読む代わりに、始まらず、その理由を知らせる。
- `forge --target` は、コンパイラがその OS 用に作れるときに使える。ひな形の `build.rs` は、そのときに `zig cc` を使う。どの OS のヘッダーも入っているため。
- まだ Rust からしか使えないもの：`Job` での裏の計算（6.6）。
- C++ の標準ライブラリや、`linker = "volund"` が知らない関数を使うときは、`build.linker = "system"` にする（13 章）。
- 検査は、Rust で書いたものと同じように、外側から見る：音声スレッドでのメモリの確保（R01）、ブロックの長さを変えたときの音（S01）、`reset()` のあとに残るもの（S05）など。

`volund::dsp` の部品（フィルターや残響など。[parts.md](parts.md)）は、ここでも使える。`build/core.h` が、24 章のヘッダー `build/volund.h` を読み込む。それぞれの関数の説明は、その中にある。入れる物も、つなぐ指定もいらない。使わない部品は、プラグインの中に入らない。

```c
static bool prepare(core *it, const core_params *p, const volund_setup *s) {
    (void)p;
    drop_parts(it); /* サンプルレートを変えて、もう一度呼ばれることがある */
    it->cut = volund_ladder_new(s);
    it->wide = volund_chorus_new(s);
    it->sway = volund_lfo_new(s);
    volund_lfo_shape(it->sway, VOLUND_SINE, 0.25f);
    return it->cut && it->wide && it->sway;
}

static void control(core *it, const core_params *p, const volund_context *cx) {
    volund_ladder_set(it->cut, p->tone.now, 0.4f);
    volund_chorus_set(it->wide, 0.7f, 9.0f, 3.0f, 0.2f, 2);
    volund_follow(it->wide, cx);
    volund_lfo_beats(it->sway, 1.5f);
    volund_follow(it->sway, cx);
}
```

| どこで | 呼ぶもの |
| --- | --- |
| `prepare()` | 前の部品に `volund_free()`、それから `volund_ladder_new(s)`。NULL は、メモリが足りないという意味 |
| `destroy()` | `volund_free(部品)`。NULL を渡してもよい |
| `reset()` | `volund_reset(部品)` |
| `control()` | 設定。曲と一緒に動く部品には、そのあとに毎回 `volund_follow(部品, cx)`。この格子が曲のどこかを伝える |
| `process()` | `volund_ladder_run(it->cut, in, out, b->frames)`。`in` と `out` は、どちらも `b->output` でよい |
| `latency()`、`tail()`、`memory()` | `volund_latency(部品)` はサンプル数、`volund_tail(部品)` と `volund_memory(部品)` は秒。何個か順に通すなら足す |

- 音は、Rust で部品を使ったときと 1 ビットも違わない。
- `volund_follow()` は、24 章の `volund_at()` と `volund_play()` の代わり。その 2 つは、まわりに VOLUND がないプログラムのためのもの。要るのは、Rust で `cx` を受け取る部品。ほかの部品には、何もしない。
- `Voices` は Rust だけ。声の中の包絡と発振器は使える。押されている鍵は `note()` で分かる。

## 7. 処理の順番

### 7.1 1 ブロックの流れ

1. 入力の NaN と ∞ を 0 にする。
2. つまみの変化を受け取る。その時刻以降の、最初の格子で効かせる。
3. 記憶に同じものがあれば、4 と 5 の代わりにそれを返す（8.3）。
4. 格子の頭なら `control()` を呼ぶ。
5. 格子かブロックの終わりまで `process()` を呼ぶ。
6. 共通の枠をかける（8.1）。
7. 出力に NaN か ∞ があれば、その格子の残りを無音にし、`reset()` を呼び、記録に残す。次の格子の頭で全部のつまみを「変わった」と知らせ、空の状態からやり直す。

格子は、曲の頭から 32 サンプルごとに区切る。同じ所を何度再生しても、同じ区切りで計算するため。

| 場面 | 格子の始まり |
| --- | --- |
| 再生中で、ホストが位置をサンプル数で教える（VST3、CLAP、AU、AAX） | 曲の頭から数えた 32 の倍数。飛んだときは、飛んだ所でも 1 回始める |
| 止まっている、または位置を教えないホスト | 音を流し始めた所から 32 サンプルごと |
| ホストの位置が、1 格子より小さくずれている | 計算の端数とみなし、そのまま数え続ける |
| 位置が 2 回続けて飛ぶ | 信用せず、普通に進むまで数え続ける |

### 7.2 なめらかさ

| つまみの動き | つなぎ方 |
| --- | --- |
| 急に変わった（画面で動かした、点が 1 つだけ届いた） | 過ぎた `smooth_ms` の間の目標を、平均した値にする。1 回だけの変化なら、`smooth_ms` で目標に着く直線になる。遅れは平均で `smooth_ms` の半分 |
| ホストが線で送ってきた（VST3 の、点と点のあいだ。AU の、線の予定） | そのまま付いていく。遅れは格子 1 つ（48 kHz で 0.7 ms） |
| 線だが、全範囲を `smooth_ms` で動くより速い | 急に変わったものとして扱う |
| 急な変化が、`smooth_ms` の間来なかった | 平均する長さを少しずつ縮めて、線に付いていく動きに戻る |
| 読み込みと `reset()` のあと | すぐ目標の値にする |

- 格子の中は直線でつなぐ。線かどうかは、同じ傾きが格子の半分より長く続いたかで決める。
- ブロックの区切り方が違っても同じ音になり、つまみの値は、それまでに指された値の範囲から出ない。
- `smooth_ms` の 3 倍より前の動きは、今の値に少しも残らない。記憶（8.3）が、これを当てにしている。

VST3 では、1 ブロックに届いた点と点のあいだを、VST3 の決まりどおり直線でつないでから、格子の頭の値を読む。決まりを守るホストは、動きが続いている間、ブロックの最後のサンプルにも点を置く。前のブロックの最後にも、このブロックの最後にも点がなく、最初の点でもう値が違うときは、どう動いてきたのかが分からない。そのときは、点の時刻で急に変わったものとして扱う（MIDI のつまみから来た点など）。

### 7.3 遅延が変わる設定

`restart = true` のパラメータが変わると、ホストに「止めて、もう一度始めてほしい」と頼む。それまでは前の設定で鳴らす。

| 形式 | 頼み方 |
| --- | --- |
| CLAP | `request_restart()` |
| VST3 | `restartComponent(kLatencyChanged)`。遅延を聞き直すだけで始め直さないホストには、続けて `kReloadComponent` も付けて頼む（Linux の Ardour 8.4 と Carla 2.5 は、これで始め直す） |
| AU | 頼む仕組みがないので、中で始め直す。つまみで変わったときは、メインスレッドの手が空いたとき。保存の読み込みと書き出しの印で変わったときは、その場で。その間のブロックは無音になる。終わったら、新しい遅延を伝える |
| AAX | VOLUND の追加分が作り直しを行う（段階 3） |

- 応じないホストには、次に変わったときにまた頼む。
- VST3 で頼めるのはメインスレッドだけで、いつ呼ばれるかはホスト次第。自動化で変わると、いつまでも頼めないことがあるので、`restart = true` のつまみは自動化できない。
- 段階 5 の「差し替え」ができたら、ホストに頼まず、中で作り直して移る形に変える。

### 7.4 休み

| 場面 | すること |
| --- | --- |
| 入力とサイドチェーンが、`memory()` 秒と遅延のぶんだけ続けて無音 | 製品の処理を呼ばず、無音を出す。CLAP・VST3・AU のホストには、出力が無音だと伝える |
| 休んでいる間に動いたつまみ | いつもと同じ速さで進める。休まなかったときと同じ音になる |
| 音が戻った | `reset()` を呼び、`control()` から始める。格子の途中で戻ったら、格子の頭までさかのぼる |
| Bypass が効いている | 製品の処理を呼ばず、遅延をそろえた原音を出す。戻すときは `reset()` を呼び、遅延のぶんがそろうまで原音を出す |
| `memory()` が 3,600 秒以上 | 休まない |

### 7.5 製品が決めた値

`cx.write(&p.drive, v)` で書いた値は、次の格子の頭から効く。ホストには、効く時刻で「動かし始め・値・動かし終わり」を伝えるので、記録された自動化で鳴らし直しても、同じ所で変わる。

- もうその値なら、何も伝えない。
- ホストの置き場が足りなければ、残りを次のブロックで続きから送る。
- VST3 では、自動化として記録されるように、メインスレッドからも同じことを伝える。
- 利用者がボタンなどで頼んだときにだけ書く。何もしていないのに書く製品は、CLAP の公式検査に落ちる。

## 8. 共通の枠

### 8.1 順番

順番：入力 → 製品の処理 → Auto gain → Mix → Output → Delta → Bypass

- Mix、Delta、Bypass の原音は、製品の遅延と同じだけ遅らせてそろえる。
- Auto gain は、直前の 3 秒のラウドネスを比べ、±18 dB まで、2 秒で追いかける。−60 LUFS 以下では動かさない（土台と同じ値）。
- Bypass は 10 ms で切り替える。遅延は変えない。完全に素通しになってから Bypass を切ると、遅延を格子単位で切り上げた時間だけ待ち、ほかの操作がなくても切り替えを始める。遅延が 0 ならすぐに始める。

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
| 覚えるもの | 製品の処理の結果だけ。共通の枠（8.1）は毎回計算する |
| 指紋 | 128 ビット。入力とサイドチェーンの音、製品のパラメータの値と動きから作る。製品が `transport()` を読むなら曲の位置・テンポ・拍子も、`grid()` を読むなら格子の番号も入れる |
| 同じとみなす条件 | `reset()` からの指紋が全部同じ。または、直前の `memory()` 秒と遅延のぶんの指紋が全部同じ。設定で `memory()` が短くなっても、10 秒の間は長いほうで比べる |
| 合わなくなったとき | 製品を停めた所が近ければ、その続きを計算して追いつく。遠ければ、直前の `memory()` 秒と遅延のぶんを、`reset()` した状態から計算し直す（それより前の、つまみの動きが残っている `smooth_ms` の 3 倍の間は、つまみだけを進める）。その間は覚えた音を鳴らし、追いついたら 5 ms かけて移る。合わせて 20 ms 以内、`memory()` が 1 秒を超える製品は 200 ms 以内 |
| 追いついたあとの音 | 停めた所の続きなら、ずっと計算していたときと同じ音。計算し直したときは、差が −120 dBFS 未満で、`memory()` を過ぎると音が少しも残らない製品なら同じ音 |
| 途中で追いつけたとき | 同じ格子のうちに追いつけば、つながずに、計算した音をそのまま出す |
| 覚えた音が、この先で終わるとき | 終わる前に追いついておき、つながずに計算へ移る |
| 置き場所 | メモリに 256 MB まで、あふれた分は SSD に 4 GB まで（全プラグインの合計）。古い順に消す。今できているのは、1 つのプラグインのファイルごとに 256 MB まで。合計での管理と SSD は、これから作る |
| 覚えない製品 | 1 格子の計算が 0.8 µs より軽い製品（覚えても得が少ない）、追いつく計算が上の時間に収まらない製品、`memory()` が 30 秒以上の製品、`write()` を使う製品、`Job`・`[[saved]]`・`[[file]]`（6.6）のどれかがある製品、`audio.replay = false` の製品 |
| 使わない場面 | プラグインを動かすプログラムが止めたとき（13 章）、書き出し中、録音スイッチが入っているとき、曲が止まっているとき、ホストが曲の位置を教えないとき |
| 後片付け | 本人だけが読めるファイルにする。DAW を閉じたら消す。落ちて残った分は、次の起動で消す |

### 8.4 途中から始める（履歴）

曲の途中の音がほしいホストは、前を全部鳴らさないなら、どれだけ前から始めればよいかを知る必要がある。余韻の長さでは分からない。コンプレッサーの余韻は無音でも、少し前に大きかった音をまだ追っている。`memory()` でも分からない。聞こえなくなるまでの長さだから。そこで、製品がサンプル数を約束し、ホストがそれを聞けるようにする。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/history-ja-dark.svg">
  <img src="../images/figures/history-ja-light.svg" width="760" alt="曲の途中の音を手に入れる 2 つの方法。1 つは、曲の初めから鳴らす。もう 1 つは、その場所の少し前から、reset() のあとの状態で始める。場所より前の音は捨てる。history() サンプル前か、それより前から始めれば、その場所から先は、どちらも 1 ビットも違わない。">
</picture>

```c
typedef struct volund_history {
    void *self;
    int64_t (*frames)(void *self, int moving); /* -1: nobody knows */
} volund_history;
```

| 形式 | どこにあるか |
| --- | --- |
| CLAP | `get_extension()` に、名前 `volund.history.1` を渡すと返る |
| VST3 | コンポーネントの `queryInterface()` に、16 文字の `volund.history.1` を ID として渡す。返る物には、`FUnknown` の 3 つのあとに関数が 1 つあり、それが返す |
| AU | プロパティ 64116、グローバルスコープ |

| 答え | 意味 |
| --- | --- |
| −1 | 分からない。曲の初めから鳴らす |
| 0 | そのサンプルだけで決まる |
| 1 以上 | その場所の、このサンプル数だけ前か、それより少し前の、マスの頭から始める。その場所から先は、曲の初めから鳴らした音と 1 ビットも違わない |

- 数に入っているもの：製品が約束した数（`history()`、6.3）、遅延、共通の枠。`moving` が 0 でなければ、動いたつまみをなめらかにつなぐ時間（7.2）、Bypass と Delta の切り替えの時間、グリッドの 2 マス（変更は次のマスの頭から効くため）も入る。0 を渡してよいのは、その場所より前でつまみが 1 つも動かない曲だけ。
- グリッドのマスの頭から始める。始める位置を、曲の初めから数えて 32 サンプルの倍数に切り下げる。製品が曲の位置を知らされるのは 1 マスに 1 回で、途中から始まったマスでは、それが別の位置になる。答えが 0 のときも同じ。
- 音の入力にもサイドチェインにも当てはまる。どちらも、始める場所から渡す。
- 始める前に：新しく作るか `reset()` し、音を始める前に、つまみを全部、曲のその場所での値にする。曲の位置は、いつもどおり渡す。
- 音を始めてから、`process()` が動いていないときに聞く。始める前と、動いている間の答えは −1。サンプルレート、設定、状態、バージョンが変わったら、聞き直す。数は、答えたその製品にだけ使える。どのビルドかは、記録（13 章）を比べると分かる。
- 再生の記憶（8.3）を止めるか、書き出しにする。記憶が計算し直した所では、−120 dBFS 未満の差が出ることがある。
- 「同じ」では、0 と −0 を同じとみなす。休みの終わりにどちらが出るかは、ブロックの切り方で変わる。
- いつも −1：音符を受け取る製品（押している鍵は、入力の中にない）。`Job`（6.6）のある製品で、書き出しでないとき（答えがいつ来るか、だれにも分からない）。Auto Gain のある製品で、それが入っているときか、`moving` のとき。製品に `history()` がないときも −1。フィルター、エンベロープ、乱数には、正直に言える数がない。自分でつまみを動かす製品（`write()`、7.5）も同じ。音を C・C++・Zig で書いた製品（6.9）は、まだ約束できない。
- 約束は、`temper` の S23 が試す。

## 9. 保存の形式

数はすべてリトルエンディアン。

| 位置 | 大きさ | 中身 |
| --- | --- | --- |
| 0 | 6 | `VOLUND` |
| 6 | 2 | 形式のバージョン（1） |
| 8 | 4 | ここから後ろの長さ |
| 12 | | 塊の並び：種類 4 文字、長さ 4、CRC-32 4、中身。CRC は、種類・長さ・中身から計算する |

| 種類 | 中身 |
| --- | --- |
| `INFO` | 製品の ID とバージョン（UTF-8） |
| `PARM` | 個数 4、続けて番号 4 と値 8（ホスト値ではなく、人が読む単位の値）の組。値は、読み込むと同じ設定に戻る数のうち、端数のないものを選ぶ |
| `VIEW` | 利用者が選んだ窓の大きさ。4 バイト（`f32`。1 が 100 %）。大きさを変えたときだけある |
| `NAME` | 音色の名前（10 章）。どこの音色かが 1 バイト（0 は Default、1 は製品、2 は利用者）、そのあとつまみが動いたかが 1 バイト（動いたら 1）、残りが名前（UTF-8）。何も動かしていない Default のときはない |
| `SAVE` | `[[saved]]`（6.6）の数。1 列ずつ、`id`（UTF-8。終わりに 0）、個数 4、数（`f32`）。製品に `[[saved]]` があるときだけある |
| `FILE` | 選んだ `[[file]]`（6.6）。1 つずつ、`id`（UTF-8）と場所（UTF-8。Linux では元のバイト列のまま）、それぞれ終わりに 0、長さ 8、SHA-256 の 32（一度も読んでいなければ、全部 0）。製品に `[[file]]` があるときだけある |

読み込みの決まり：

- 長さか CRC が合わなければ、何も変えずに失敗を返す。一部だけ反映しない。
- `INFO` の製品 ID が違えば断る。ほかの製品の設定を、番号だけ合わせて読まない。
- 知らない種類の塊と、知らない番号は読み飛ばす。足りないパラメータと、足りない `[[saved]]` の数は既定値。書かれていない `[[file]]` は、選んでいない状態になる。
- 新しい形式のバージョンは断る。推測で読まない。
- 先頭が違うときは、製品が用意した読み替え（`legacy()`）を 1 回だけ試す。前からある製品を移すときに使う。

## 10. プリセット

プリセットは、名前の付いた 1 つの音色。使う人が窓で作れて、製品に付けておくこともできる。

### 10.1 ファイル

拡張子は `.vpreset`、中身は UTF-8 のテキスト。**ファイルの名前が、そのまま音色の名前になる**。だから、ファイルの名前を変えれば音色の名前も変わる。

```text
VOLUND-PRESET 1
plugin=com.example.first-blade
drive=9.5
tone=8000
shape=Soft
volund.mix=100
```

- 初めの 2 行は、この順に最初に書く。そのあとは 1 行に 1 つずつ `id=値` を書き、順番は問わない。数の小数点は `.` で、単位は付けない。段のあるつまみは、段の名前を書く。
- Bypass と Delta のほかは、全部のパラメータが入る。この 2 つは聴き比べるためのもので、音色の一部ではないので、プリセットを読み込んでも変わらない。
- `[[saved]]` のうち `preset = true` の行（6.6）も入る。`profile=0.5 0.25 -3e-20` のように、その行の数を全部、空白で区切って書く。1 行に収まらなければ、数の順に何行かに分け、どの行も `id` から始める。使うのは、全部そろっているときだけ。ちょうど `count` 個でないか、読めない数があれば、その行は既定値になり、書いてあった行は読み飛ばしたものに数える。
- ファイルにないパラメータと、ファイルにないこの行は、既定値になる。範囲の外の数は、近いほうの端になる。使えない行（知らない ID、数でも段の名前でもない値）は読み飛ばし、いくつあったかを窓に出す。
- 数は、読み戻したときに同じ値になるだけの桁を書く。だから、ある形式や DAW で保存したファイルは、ほかでもまったく同じ音になる。
- 256 KB、8,192 行、1 行 1,024 バイトまで（VOLUND の元になったコードと同じ値）。人から受け取ったファイルとして扱い、信用しない。この大きさを超えるものと、ほかの製品のものは読み込まない。
- 先に一時ファイルに書き、それを前のものと入れ替える。途中で電源が切れても、前のものは残る。

### 10.2 置き場

| OS | フォルダ |
|---|---|
| Windows | ドキュメントの中の `<メーカー>\<製品>` の `Presets` |
| macOS | `~/Library/Audio/Presets/<メーカー>/<製品>` |
| Linux | `$XDG_DATA_HOME/<メーカー>/<製品>/Presets`（この変数がなければ `~/.local/share`） |

- macOS で書類フォルダに置かないのは、そこを読むと、macOS が DAW の名前で使う人に許可を求めるため。
- メーカーと製品の名前のうち、ファイル名に使えない文字は `_` にする。
- フォルダは、初めて音色を保存するときに作る。保存しなければ、PC には何も書かない。

### 10.3 窓での使い方

いまの音色の名前は、いちばん上の行の、製品名と Bypass の間にある。名前のあとの点は、そのあとつまみが動いたか、`preset = true` の行の数が変わったしるし。両側の矢印で、前と次の音色に替わる。名前を押すと一覧が開く。上から順に：

1. **Save as…** 名前を書いて保存する。同じ名前の音色をもう持っていれば、入れ替える前に聞く。
2. **Back to …** 別の音色に替えたあとだけ出る。保存していなかった分も含めて、替える前の音に戻る。いくつも聴き比べたあとなら、最後に保存したか、つまみを動かした音に戻る。
3. **Default** 全部のパラメータが既定値の音。
4. 製品に付いている音色。
5. 自分で保存した音色。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/sounds-ja-dark.svg">
  <img src="../images/figures/sounds-ja-light.svg" width="760" alt="何も開いていない、一覧が開いている、名前を書いている、入れ替えるか聞いている、の 4 つの場面で、それぞれの操作が何をするか。空いたマスはない。">
</picture>

- 名前は 40 文字まで。どれかの OS でファイル名に使えない文字（`< > : " / \ | ? *`）、先頭の点、Windows が自分用に取ってある名前（`CON` など）は、どの OS でも使えない。ファイルを誰にでも渡せるようにするため。同じ理由で、どのパソコンでも見えるとは限らない文字（11.6）も、窓では打てない。
- ファイルを書けない、読めないときは、同じ場所にそう出す。
- どの音色か、そのあとつまみが動いたかは、プロジェクトと一緒に保存する。
- DAW からは、音色を替えると、値の違うつまみが 1 つずつ動いたように見える。だから DAW で取り消せるし、オートメーションを書いている最中なら記録される。`[[saved]]` の数は DAW から見えないので、こうはならない。DAW で取り消すと、つまみだけが戻る。**Back to …** なら、両方戻る。
- 音色を消すときは、フォルダからそのファイルを取り除く。
- キーで使うときは、最後のボタンの次の Tab でこの行に来る（その次は最初のつまみに戻る）。左右の矢印で前と次の音色、Enter で一覧が開く。一覧では、矢印で行に印を付けて Enter で選ぶ。

### 10.4 製品に付ける音色

プロジェクトのフォルダの `presets/` に `.vpreset` を置く。`volund check` が全部を読んで調べ、`volund forge` がプラグインの中に入れるので、別にファイルを配らなくてよい。一覧には名前の順に並ぶ。ここでは、使えない行、範囲の外の数、2 回書いたパラメータ、個数の違う `[[saved]]` の行は、エラー（C01）にする。作る人がまだ直せるため。ファイルは、このフォルダの直下に 512 個まで。

いちばん簡単な作り方は、窓で保存して、10.2 のフォルダからそのファイルを写すこと。

## 11. 画面

長い一覧の動きが止まったら、窓に収まる列だけを描く。余白を押しても隠れた列の項目は選ばれない。余白にポインターを置くか押すと、一覧が 1 列ずつ進む。

### 11.1 部品

`volund.toml` に窓のことを何も書かなければ、全部が自動で並ぶ。左の名前は、`volund look` での呼び名：

| 部品 | 使いどころ |
| --- | --- |
| `v-knob` | 連続する値と、回して選ぶ段階 |
| `v-switch`・`v-select` | 段階 |
| `v-meter` | `[[readout]]`（5.4） |
| `v-button` | `[[action]]`（5.5） |
| `v-own` | 製品のコードで作った部品（11.2） |

どの値の部品も、ドラッグ、ホイール、ダブルクリックで既定値、数値の直接入力、矢印キーで動く。マウスを 0.7 秒休めるか、Tab で来たときに、`help` が窓の端に出て、部品を使うと消える。ボタンの `help` も同じ。製品が自分で描く部品（11.2）では、出ない。

| 操作 | つまみ | 段階のもの |
| --- | --- | --- |
| 引く | 上か右へ 200 画素（等倍）で、端から端まで | 名前を押して選ぶ |
| ホイール | 1 刻みで 1 % | 1 つ隣へ |
| Shift を押しながら | 引くのは 8 分の 1、ホイールと矢印は 10 分の 1 の細かさ | 同じ |
| 2 回続けて押す、Delete | 既定値に戻る | 既定値に戻る |
| 名前を押す、数字を打つ | 数と単位を打てる。小数点は「.」でも「,」でもよい。Enter で決まり、Escape でやめる | なし |
| Tab、矢印、Home、End | 次の部品へ、少し動かす、端まで | 同じ |

`1,000` は、国によって「1」とも「千」とも読むので、受け付けない。`1000` か `1` と打つ。

`[[action]]` は、いちばん下に、つまみと同じ列にそろえて、書いた順に並ぶ。選ぶものの右に全部が入るなら、その行に並ぶ。どのページでも見える。離したときに決まる。`hold = true` のものは、0.9 秒押し続けたときに決まり、それまでの長さが絵で見える。取りやめるには、押したまま外へ動かす。Tab で選んで Enter でも押せる（長押しは Enter で始まり、Escape で取りやめ）。

見た目は `action.look` で選ぶ。どれも、押した所を中心に動き、進み具合（`cx.show`）と長押しの長さも、その形のまま見せる：

| `look` | 見た目と動き |
| --- | --- |
| `lap`（既定） | 太い線が指の下へ集まり、離すと枠を 1 周する |
| `ink` | 指の所から墨が広がり、離すと落ちる |
| `cut` | 斜めに切れて、ずれて、また合わさる |
| `strike` | 鎚で打ったようにつぶれて、火花が飛ぶ |
| `stack` | 5 本の細い線が、1 本の太い線に集まる |
| `curl` | 下の線が曲がりながら伸びて、文字を囲む |
| `twang` | 上下の弦を、指の所ではじく |
| `keys` | 1 文字ずつが鍵。指の所から波が渡る |
| `eclipse` | 影が丸を横切る。重なったとき、光が漏れる |
| `ripple` | 線の野原が指をよけ、離すと波が広がる |
| `shut` | 上下の太い線が、文字の所で閉じる |
| `halftone` | 点がふくらみ、波になって渡る |
| `well` | 枠の中の枠が、指と反対へ沈む |

キーは、窓の中を押したあとの、要る間だけ預かる。空白キーは使わない（DAW の再生に残す）。

`[[page]]` を 2 つ以上書くと、窓もそのページに分かれ、上に並んだ名前を押してめくる。Bypass はどのページでも見える。ページに入れなかったつまみは、窓に出ない。`page` を書かなければ、高さ 660（等倍の画素）に入るうちは 1 枚に全部を並べ、入らなければ自動の 8 個ずつに分ける。Tab で次の部品へ進むと、ページも付いてくる。

段階のものは、名前が横に並べば全部見せて、選んだものの下を太い線にする。Off と On だけなら切り替え、入りきらなければ開いて選ぶ形になる。値はどれも、押した瞬間に変わる。

見た目は、つまみごとに `param.look` で選べる。書かなければ標準の形。連続する値で使えるもの：

| `look` | 見た目と動き |
| --- | --- |
| `uncurl` | つかむと、輪がほどけて物差しになる |
| `swell` | 押すと太り、行き過ぎて戻る |
| `centre` | 0 の所に目盛りがあり、少し引っかかる |
| `hand` | 時計の針。先の目盛りが大きくなる |
| `coil` | うずまき。中心のまわりを 3 周で、端から端まで |
| `vernier` | 中心から離して引くほど、10 倍まで細かくなる |
| `line` | まっすぐな線。押した所へ飛び、動いている間は先が尖る |
| `string` | まっすぐな弦。0 で少し引っかかり、離すと揺れる |

段階のある値を、つまみの場所で回して選ぶもの。名前が長くても、開かずに選べる：

| `look` | 見た目と動き |
| --- | --- |
| `notch` | 輪を段で分ける。選んだ段がふくらむ |
| `dock` | 段が横に並び、指のまわりがせり上がる |

Off と On だけの切り替えで使えるもの：

| `look` | 見た目と動き |
| --- | --- |
| `slide` | 太い所が、線の上を滑る |
| `check` | ひと筆で書いて、ひと筆で消える |
| `power` | 入ると、輪が閉じる |
| `lever` | 山を越えて、倒れる |
| `polarity` | 波が、ひっくり返る |

名前が横に並ぶものの、下の線の動き：

| `look` | 動き |
| --- | --- |
| `gather`（既定） | 押した瞬間に太くなり、ためてから出る |
| `waveform` | 線が、選んだ音の波形になる |
| `chase` | 先が先に伸びて、後ろが追いつく |
| `swim` | 波になって泳ぐ |
| `drop` | 細い線の中を、太さだけが流れる |
| `pluck` | 細い線が、弦になって揺れる |
| `bounce` | 玉になって、となりへ跳ぶ |
| `roll` | 巻いて輪になり、転がる |
| `surge` | ためた太さが、波の高さに変わる |
| `inchworm` | 山になって、前へ伸びる |
| `grains` | 粒に割れて飛び、また 1 本になる |
| `dent` | 選んだ所が沈み、滑り落ちてくる |

`waveform` の形は、決まった絵ではない。鳴らしているものとは別に製品を 1 つ作り、750 Hz・0 dBFS の正弦波を 0.1 秒ほど通して、出てきた 1 周期を線にする。ほかのつまみは今の値、共通の枠（Mix・Output など）はかけない。大きさは、いちばん高い所でそろえる。つまみを動かし続けている間は、1 秒に 15 回まで聞き直す。

`[[readout]]` は、製品の名前の下に、つまみと同じ列にそろえて、書いた順に並ぶ。どのページでも見える。見せ方は `readout.look` で選ぶ。どれも、続けて 2 回押すと初めの様子に戻る。音（`input`・`output`）で使えるもの：

| `look` | 見せ方 |
| --- | --- |
| `peak`（既定） | 左右の棒。いちばん高かった所にしるしが残り、0 dB を超えると、消すまで色が付く |
| `swell` | 大きいほど太る、1 つの形 |
| `needle` | 針 |
| `ladder` | 段の並び |
| `loudness` | 聞こえる大きさ（LUFS）。目標を選べる |
| `spectrum` | 高さごとの大きさ。上にマウスを置くと、その高さを読める |
| `spectrogram` | 横が時間、縦が高さ。押している間は止まる |
| `history` | 直前の 6 秒の波形。押している間は止まる |
| `scope` | 左右の広がり |
| `correlation` | 左右がどれだけ同じか。−1〜+1 |
| `stage` | 音が、左右のどこから聞こえるか |
| `notes` | 12 の音の、どれが強いか |

グラフ。押している間は止まり、2 回押すと元に戻る：

| `look` | 見せ方 |
| --- | --- |
| `bars` | 棒。31 本。3 分の 1 オクターブずつ。上は少し前の頂点 |
| `mirror` | 鏡。周波数の形を、上下に開く |
| `wave` | 止まる波形。立ち上がりにそろえるので、止まって見える |
| `roll` | 流れる波形。直前の 4.6 秒 |
| `rain` | 点の写真。横が時間、縦が高さ、丸の大きさが音の大きさ |
| `contours` | 等高線。直前の 2.4 秒の地図 |
| `rivers` | 三本の川。高い音・中・低い音。大きいほど太い |
| `sides` | まんなかと広がり。上がまんなかの音、下が広がりの音 |
| `phase` | 位相。高さごとに、上なら安全、下だと打ち消し合う |
| `habits` | くせ。高さごとに、長くいた大きさほど太い |
| `score` | 譜面。4 オクターブの、鳴った音の名前 |
| `chord` | 和音。5 度の順に並べた 12 の音。形が和音になる |
| `strings` | 弦の列。鳴った高さの弦が震える |
| `corona` | 光の輪。輪のまわりの周波数 |
| `bloom` | 種。まんなかが低い音、外が高い音 |
| `matrix` | 明かり。8 × 8 の明かりが落ちていく |
| `flow` | 風見。針の野原 |
| `air` | 空気。波の圧力で、粒が寄ったり離れたりする |
| `beats` | 干渉。2 つの音が、水の上で重なる |
| `moire` | 縞。2 組の輪が、低い音でずれる |
| `swing` | 振り子。そろっては、また崩れる |
| `drift` | 歯車。8 周する 1 本の線 |
| `moon` | 月。明るい側が回る |

立体。引くと回り、2 回押すと元の向きに戻る：

| `look` | 見せ方 |
| --- | --- |
| `waterfall` | 滝。直前の 2.4 秒が山の列になる。手前がいま |
| `terrain` | 地形。音の大きい所が盛り上がる土地 |
| `sphere` | 玉。低い音でふくらむ玉 |
| `torus` | 太い輪。切り口の 1 つが 1 つの帯。大きいほど太い |
| `blocks` | 街。奥行きが音の高さ、横が時間 |
| `tunnel` | トンネル。低い音の輪が、奥から飛んでくる |
| `helix` | らせん。1 周が 1 オクターブ。同じ名前の音が縦に並ぶ |
| `spikes` | とげ。まんなかが低い音、先が高い音 |
| `ripple` | 広がる輪。低い音のたびに、輪が広がる |
| `speaker` | スピーカー。低い音で、まんなかが前後に動く |
| `ribbon` | 帯。ねじれた帯。大きいほど広くなる |
| `vortex` | 渦。上がいま。過去が吸い込まれていく |
| `shell` | 巻き貝。内側が低い音、口が高い音 |
| `lathe` | ろくろ。周波数の形を、土のように回す |
| `carousel` | 回る帯。直前の 4 秒が、1 周の帯になる |
| `groove` | 溝。外側がいま、内側が 5 秒前 |
| `lattice` | 格子。まんなかが低い音、角が高い音 |
| `strands` | 二重らせん。段の 1 つが 1 つの帯 |
| `spring` | ばね。上から、高い音・中・低い音のばね |
| `gyro` | こま。外から、低い音・中・高い音の輪 |
| `cube` | 箱。どの面も、直前の 1 秒を見せる |
| `room` | 部屋。音が壁で跳ね返る |
| `dome` | 天井。6 つの音が頭の上を回る |
| `orbit` | 軌道。大きかった所が太く残る道 |
| `tie` | 結び目。終わりのない 1 本の線 |
| `faders` | 卓。ひとりでに動くフェーダー |

水・火・光。触ると動き、音でも動く。2 回押すと初めに戻る：

| `look` | 見せ方 |
| --- | --- |
| `marble` | 墨流し。押すと墨が落ちる。押し続けると墨と水が交互に。なぞると混ざる |
| `plume` | 水に落ちたインク。2 万粒のインクが、沈みながら広がる。押すと落ちる |
| `swarm` | 群れ。1 万の粒。低い音で散り、次の形に集まる |
| `caustics` | 水の底の光。波で曲がった日の光。水面に触れられる |
| `aurora` | オーロラ。音の大きさだけ伸びるカーテン。引くと寄る |
| `beams` | 光の筋。1 つの明かりから 25 本。左が低い音。明かりは動かせる |
| `beads` | 水滴。引っぱる、くっつける、何もない所を押すと増える |
| `pool` | 水面。触ると波が立つ。音が来ると雨粒が落ちる |
| `fire` | 火。左が低い音、右が高い音。指は火種になる |
| `bolt` | 雷。触った所に落ちる |
| `smoke` | 煙。ほどけていく糸。手で払える |
| `sand` | 砂。板の動かない所に、砂が集まる |
| `grass` | 草。指で分けられる |
| `glass` | カットガラス。面ごとに、後ろの波が違う向きに見える。強い音でひびが入り、ひとりでにふさがる |
| `anvil` | 金床。音が鳴るたびに槌が打ち、火花が跳ねる。押しても打てる |
| `breath` | 息。音でふくらむ見えない玉を、流れがよけていく |
| `tide` | 潮。音が大きいほど満ちる。月を引くと、潮がついてくる |
| `wire` | 1 本の弦。鳴っている倍音の形に震える。つまんで離すと、はじける |
| `ember` | 熾火（おきび）。炭が音で芯から熱くなる。なぞると、息を吹きかけたように燃える |

グラフ・立体・水・火・光は、画像を使わず、毎回計算して描く。どれも高さは 246 で、横いっぱいに広がる。音が止まり、動きが収まると、描くのをやめる。

`change` で使えるもの。どれも、前と後の 2 つの音から窓の側で測る：

| `look` | 見せ方 |
| --- | --- |
| `overlay`（既定） | 前と後の周波数を重ねる。細い線が前、太い線が後。右上は、大きさが何 dB 変わったか |
| `difference` | 効き方の曲線。帯ごとに何 dB 変わったかを、鳴っている音から測る。まんなかの線が 0 dB。目盛りは ±6・12・24・48 dB から、収まるものに変わる |
| `transfer` | 横が入る大きさ、縦が出る大きさ。ななめの線の上なら、変わっていない |
| `ghost` | 直前の 3 秒の波形。輪郭が前、塗った所が後。押している間は止まる |
| `residue` | 変わった分だけの周波数と、元の音との比。細い線は元の音 |

`overlay`・`difference` は、上にマウスを置くと、その高さで何 dB 変わったかを読める。

`gain-reduction` で使えるもの：

| `look` | 見せ方 |
| --- | --- |
| `reduction`（既定） | 上から下がる棒と、これまでの跡 |

`value` で使えるもの：

| `look` | 見せ方 |
| --- | --- |
| `trace`（既定） | 直前の 6 秒の線。押している間は止まる |
| `level` | 今の値だけ。0 をまたぐ目盛りなら、0 から左右へ伸びる |

ほかに、[もっとある窓の部品](looks.md) の表の名前も書ける。

`loudness`・`spectrum`・`spectrogram`・`history`・`overlay`・`difference`・`ghost`・`residue`・`trace` は横に広く、行の空いた所まで広がる。

### 11.2 窓を自分で組み立てる

`[[place]]` を 1 つでも書くと、書いたものだけが、書いた場所に出る。VOLUND 本体は直さなくてよい：

```toml
[ui]
size   = [460, 380]
hidden = ["volund.output"]   # わざと窓に出さない

[[place]]
id = "volund.title"
at = [28, 18]

[[place]]
id    = "drive"
at    = [28, 70]
scale = 1.5

[[place]]
own    = "parts::pad"        # 自分の部品
params = ["tone", "volund.mix"]
at     = [260, 70]
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/place-ja-dark.svg">
  <img src="../images/figures/place-ja-light.svg" width="760" alt="volund.toml の [[place]] が、つまみと自分の部品の置き場所を決める。自分の部品は、values() でつまみを動かし、set() で今の位置を受け取る">
</picture>

- **いまの窓から始められる。** `volund look --places` が、いまの並びを `build/look/places.toml` に書き出す。それを `volund.toml` に入れても、窓は 1 ピクセルも変わらない（`ui.size` があるときは、線の端の濃さが 255 段階のうち 2 まで違うことがある）。そこから動かしていく。自動で分かれたページは、`[[page]]` として書き出す。
- 枠の行は 3 つ：`volund.title`（製品の名前）、`volund.sounds`（音色の名前。10 章）、`volund.pages`（ページの名前）。`page` を書いた部品はそのページでしか見えないので、`volund.pages` も要る。
- `volund.toml` に書いた順番に関係なく、メーターと自分の部品が後ろ、つまみとボタンが前。押したときは、前にあるものが受け取る。開いた一覧は、いちばん上の行より下を覆う。その行の境目をまたぐ部品があるときと、下に 3 つぶんの高さがないときは、窓の全部を覆う。
- `scale` は、部品をまるごと大きくする。端から端まで引く長さは、200 ピクセルのまま。
- 置いてもなく、`ui.hidden` にもないつまみは、`volund check` が知らせる（U02）。窓からはみ出していれば、`volund temper` が止める。
- 同じつまみを、2 か所以上に置いてもよい。どれも一緒に動く。

**指で動かす曲線**は、何個かのつまみを 1 度に動かす。`look` で選び、どのつまみが何の役かを書く：

```toml
[[place]]
look    = "eq"
at      = [28, 56]
readout = "spectrum"         # 線の後ろに見せる音。なくてもよい
bands   = [
  { shape = "low-cut", hz = "cut" },
  { shape = "bell",    hz = "mid.hz", gain = "mid.gain", q = "mid.q" },
]

[[place]]
look  = "envelope"
at    = [28, 320]
knobs = { attack = "attack", release = "release" }
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/curves-ja-dark.svg">
  <img src="../images/figures/curves-ja-light.svg" width="760" alt="指が曲線の点を引く。部品はその場所を、周波数と量の 2 つのつまみの値にして、つまみを 2 つ回したときと同じように DAW へ渡す。音のフィルターがその値を受け取る。窓も、同じフィルターをもう 1 組持っていて、同じ値から線を描く">
</picture>

| `look` | 動かすもの | 操作 |
| --- | --- | --- |
| `eq` | 8 個までの `bands`。`shape` は `low-cut`・`high-cut`・`low-shelf`・`high-shelf`・`bell`。`hz` は単位が Hz のつまみ。`gain` は dB のつまみで、カットにはない。`q` はつまみか数で、書かなければ 0.7 | 点を引く。横が周波数、縦が量。ホイール・`[`・`]` で Q。Enter で次の帯域 |
| `compressor` | `knobs = { threshold, ratio, knee }`。`knee` はなくてもよい。threshold と knee の単位は dB | 折れ目を引くと threshold、右の端を引くと ratio。ホイール・`[`・`]` で knee |
| `envelope` | `knobs = { attack, decay, sustain, release }`。一部だけでもよい。`sustain` には `decay` が要る。`decay` と `release` があれば、`sustain` も要る | 角を引く。横が時間で、decay の終わりの点は、縦に引くと sustain も動く。Enter で次のつまみ |

- DAW には、つまみを 1 つずつ回したときと同じように記録される。記録されるのは、本当に動いたつまみだけ。
- 点を二度押しすると、その点が動かすものだけが初めの値に戻る。点のない所なら、全部が戻る。
- `eq` の線は `volund::dsp::Filter`、`compressor` の線は `volund::dsp::Compressor` の式から描く。だから、音も同じ部品で、同じ Q と knee で作れば、絵と音が合う。`low-cut` は `high_pass()`、`high-cut` は `low_pass()`。別の種類のフィルターを使うと、音は線と違うものになる。
- `envelope` の角は、つまみの位置をそのまま表す。時間の長さに比例した絵ではない。
- `eq` の `readout` は `kind = "input"` か `"output"`、`compressor` の `readout` は `kind = "input"` のもの。小さい点が、今の音。サイドチェインの音は表さない。`envelope` には書けない。
- 幅（`width`）は、`eq` が 728 で 360 以上、`envelope` が 476 で 240 以上。`compressor` はいつも 224。
- 曲線が出るのは、`[[place]]` で置いた製品だけ。自動で並ぶ窓は変わらない。

**マウスで弾く鍵盤**は、音符を受け取る製品で使える。**A と B の聴き比べ**は、どの製品でも使える：

```toml
[[place]]
look = "keyboard"
at   = [28, 392]

[[place]]
look = "compare"
at   = [532, 14]
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/played-ja-dark.svg">
  <img src="../images/figures/played-ja-light.svg" width="760" alt="窓の鍵盤に指がある。鍵が下りるか上がるたびに、窓はその鍵の回数を 1 つ増やす。次のブロックの初めに、音の処理が回数を読む。奇数なら、その鍵は押されている。その音符は DAW からの音符と合わさり、楽器が両方を鳴らす。押されている鍵は窓に戻り、窓がその鍵を光らせる">
</picture>

- `keyboard` の幅は 728 で、C2 から 4 オクターブ（中央のドが C4 で、番号は 60）。`width` で白鍵の数が変わる。白鍵 1 つが 26 で、182（1 オクターブ）以上。ホイールで、1 オクターブずつ上下に移る。
- 鍵の手前を押すほど強い音になる。いちばん奥が 0.35、いちばん手前が 1。押したまま動かすと、次の鍵に移る。
- DAW から来た音符でも、鍵が光る。どのチャンネルの音符でも光る。
- ここで弾いた音は、聞こえるだけで、録音されない。DAW には伝えない。チャンネル 1 の音符として、ブロックの初めに届く。だからタイミングの細かさは、窓とブロックの間隔まで。音を試すためのもの。
- 同じチャンネルにつないだ、もう 1 台の鍵盤と同じ。DAW が同じ鍵を鳴らしているときは 1 つの鍵として扱い、先に離したほうで音が止まる。
- マウスのためのもの。パソコンのキーでは弾けず、Tab も止まらない。
- `compare` は、Bypass を除くすべてのつまみと、`preset = true` の `[[saved]]` の数値を、2 組持つ。初めは、B も A と同じ。A か B を押すと、その音になる。左・右・Enter のキーでも切り替わる。Copy を押すか C のキーを押すと、いま聞こえているほうを、もう片方に写す。
- 切り替えると、DAW からは、違っているつまみが全部一度に動いたように見える。オートメーションを書き込んでいるときは、書き込まれる。
- 音色の名前と、**Back to …** は、A と B で別々に持つ。聞こえていないほうは、プラグインがある間だけ残る。プロジェクトには保存しない。保存されるのは、聞こえているほう。
- どちらも、1 つの製品に 1 つまで。U02 では、つまみを動かす部品に数えない。つまみは、それぞれ別に置く。

**ファイルを選ぶ場所**は、`[[file]]`（6.6）を落とすか選ぶ所で、波形もここに出る：

```toml
[[place]]
look    = "file"
file    = "sample"
readout = "play"     # 今鳴っている位置。出したいときだけ
at      = [28, 62]
```

- 幅は 728 で、420 まで狭くできる（`width`）。高さは 168。
- 「Choose」で、OS のファイルを選ぶ画面が開く。Linux では、デスクトップのもの（`xdg-desktop-portal`）を使う。それがない環境では、窓でそう知らせる。落とすことはできる。
- ファイルを落とせる。製品のファイルが 1 つだけなら、窓のどこに落としてもよい。いくつか一度に落とすと、最初のものを使う。
- キーでは、Enter で選び、Delete で外し、中身が変わったファイルは U で使う。
- `readout` は `kind = "value"` のもの。0〜1 で、音がどこまで進んだかを渡すと、そこに縦線が出る。0 より小さければ出ない。
- 1 つのファイルに、場所は 1 つ。つまみは動かさない。

**自分の部品**は、製品のコードの中の関数。`params` に書いたつまみを受け取り、`Piece`（自分を線と文字で描くもの）を返す。要るものは `use volund::draw::*;` でそろう。そのまま動く例は、[窓の部品](window.md) の 1.1 にある。

| 何 | どうなるか |
| --- | --- |
| 値 | つまみの動く幅と同じ 0〜1 で、`params` の順。`Knob::text(x)` は人が読む形の値、`Knob::place(x)` は人が読む単位の値の位置 |
| DAW から | 窓が開く前と、つまみがほかで動くたびに `set(values)` が呼ばれる。その部品を押している間は呼ばれない。最初の絵の前に、そこへ動くための `step()` が 1 秒ぶんまで呼ばれる |
| DAW へ | 触る・キーのたびに `values()` を読み、変わったものを DAW に渡す。「つかんだ」「離した」の組は VOLUND が送る。押している間に窓が消えたときも送る |
| 段階 | DAW に渡るのは、いちばん近い段階。離したときに、本当の位置が `set` で届く |
| 初めの値に戻す | 二度押しか Delete で、その部品のつまみが全部初めの値に戻り、`reset()` が呼ばれる。押した所のつまみだけを戻したいときは、`twice(at)` の中で戻して `true` を返す |
| キー | `params` があれば、Tab で止まる。使ったキーには `key()` が `true` を返す |
| 音 | `readout` を書けば `hear()`。`kind = "change"` なら `weigh()` |
| 中の間違い | panic したら、その場所に名前を赤で出す。窓のほかの部分・音・DAW は続く |

### 11.3 決まり

- 値を見に行くのは 1 秒に約 60 回。描くのは、変わった所だけ。窓を閉じている間は 0 回。
- 描くのに使う時間は、全体の 4 割まで。1 回に 6.4 ミリ秒より長くかかる窓は、描く回数のほうが減る（10 ミリ秒なら 1 秒に約 30 回）。動く速さと、触ってから値が変わるまでの速さは変わらない。
- 窓を閉じたら、メモリを返す。

### 11.4 自由な窓（まだ）

線と文字では作れない窓もある。JavaScript で動く HTML のページなど。そのときは `ui.engine = "web"` で、OS の WebView に `ui/index.html` を出せるようにする。

| | 軽い窓（今ある） | 自由な窓（まだ） |
| --- | --- | --- |
| 作り方 | `[[place]]` と、Rust の部品 | HTML・CSS・JavaScript |
| 描くもの | VOLUND（CPU で描く） | OS の WebView |
| ブラウザの共有 | 使わない | Windows は同じ作者のプラグインで 1 つ、Linux は同じ DAW で 1 つ。macOS は未確認 |

```js
const drive = volund.param("drive");
drive.value;                       // 人が読む単位の値
drive.text;                        // "6.0 dB"
drive.set(9.5);                    // ホストの自動化にも記録される
drive.onChange(v => { /* … */ });
volund.readout("gr");              // [[readout]] の値
volund.action("learn", "start");   // [[action]] を呼ぶ
```

- 約束するのはこの API だけにする。ページと VOLUND の間でやり取りする文字の形は約束しない。
- 外への通信は、ページの設定（Content-Security-Policy の `default-src 'none'`）で止める。
- ページから届いたものは、長さ・番号・範囲を確かめてから使う。1 回 1 MB まで。
- 日本語の入力は、軽い窓でもまだ。

### 11.5 窓の口

| 形式 | 窓の種類 | 大きさの数え方 | 時計 |
| --- | --- | --- | --- |
| CLAP | `x11`・`win32`・`cocoa` | Linux と Windows は画素、macOS はポイント | Linux ではホストの `clap.timer-support`、なければ自分のスレッドから呼んでもらう。Windows と macOS では窓が持つ |
| VST3 | `X11EmbedWindowID`・`HWND`・`NSView` | 同じ | Linux ではホストの `IRunLoop`。持たないホストでは開かない。Windows と macOS では窓が持つ |
| AU | `kAudioUnitProperty_CocoaUI` | ポイント | 窓が持つ |

- ホストの窓の中に開く。浮かぶ窓（floating）は作らない。
- 利用者が OS で選んだ倍率の 100 % で開く。`ui.zoom` の間で大きさを変えられる。縦横の比は変わらない。選んだ大きさはプロジェクトと一緒に保存し、次はその大きさで開く。
- `ui.theme = "auto"` では、Windows と macOS でアプリを暗い見た目にしていれば、暗く開く。Linux には、どのデスクトップも書く決まった場所がないので、明るく開く。
- 比の合わない大きさにされたら、入る大きさで、まんなかに描く。
- 窓で動かした値は、つかんだ、動いた、離した、の順でホストに届き、自動化として記録される。つかんだまま窓が隠れても、消えても、離したことにする。
- `volund forge --no-window`（13 章）で作った製品には窓がなく、ホストにもそう答える。
- Linux では X11 のサーバーと直接話す。部品のライブラリは要らない。Wayland のデスクトップでは、XWayland を通す。

### 11.6 文字

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/letters-ja-dark.svg">
  <img src="../images/figures/letters-ja-light.svg" width="760" alt="ラテン文字・キリル文字・記号の形は VOLUND の中にある。日本語・中国語・韓国語・ギリシャ語は、このパソコンの書体から取る。絵文字・アラビア文字・タイ文字などは □ になり、volund check が知らせる。">
</picture>

- 名前は、ラテン文字かキリル文字を使うヨーロッパの言葉と、ベトナム語で書ける。これらの文字は、プラグインの中に入っている。
- 日本語・中国語・韓国語・ギリシャ語は、OS に初めからある書体か、利用者が入れた書体のファイルから読む。そのために OS の機能は呼ばない。1 つの文字を調べるのは 1 回だけで、あとは形だけを持つ。太さは、ふつうの太さになる。
- Linux でその書体があるかは、入れたものによる。なければ、そのパソコンでは □ になる。
- 太さを変えられる書体（可変の書体）は、初めの太さで使う。`CFF2` という種類は読まない。
- 印の付いた文字は、分けて書いてあってもよい。macOS は、ファイルの名前をそう書く。`e` と `´` は é になる。日本語の濁点・半濁点と、韓国語の音節も同じ。
- 窓に打てるのは、é や ж のように、1 つのキーで出る文字。日本語や中国語の変換（IME）は、まだ使えない。音色にそういう名前を付けるときは、ファイルの名前を変える。
- 文字どうしがつながる言葉、右から左へ書く言葉、印を重ねる言葉（アラビア語・ヘブライ語・タイ語・ヒンディー語など）と、絵文字は □ になる。`volund check` が知らせ（U04）、`volund temper` の U04 は不合格になる。答えは、調べるパソコンにどの書体があるかでは変わらない。

### 11.7 読み上げソフト

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/aloud-ja-dark.svg">
  <img src="../images/figures/aloud-ja-light.svg" width="760" alt="窓は、いま何があるかをコマごとに書き、読み上げソフトはそれを読む。頼みごとは次のコマで、キーと同じに行う。キーの行き先と、そこで変わった値だけを知らせる">
</picture>

Windows では UI Automation に、macOS では AppKit のアクセシビリティの口に、窓が答える。製品の側ですることは、`help` を書くことだけ。Linux には、まだない。

| 何 | Windows | macOS | 伝えること | 頼めること |
| --- | --- | --- | --- | --- |
| つまみと、段から選ぶもの | スライダー | スライダー | 名前、`help`、`6.0 dB` のような値の言葉、どこにあるか（0〜100 か、段の番号） | 数か、値の言葉。macOS では、1 段上げる・下げる、押す、も |
| 切と入 | チェックボックス | チェックボックス | 名前、`help`、入っているか | 押す |
| `[[action]]` と、音色の名前 | ボタン | ボタン | 名前と `help`。音色では、どれか、変えてあるかも | 押す |
| ページの名前 | タブ | ラジオボタン | 名前と、出ているか | 押す |
| `[[readout]]` | テキスト | テキスト | 名前と、言葉にできるなら、いま示しているもの | |
| 窓の下の段の列（25） | ボタン。Delay はテキスト | ボタン。Delay はテキスト | `Output: Default` のように、見出しと、いまの中身 | 押すと、一覧が開く。Delay には何も頼めない |
| 開いた一覧の行 | リストの項目 | ラジオボタン | 名前、印が付いているか。Windows では、いくつのうちの何番目かも | 印を付ける、押す |
| 打っている欄 | 編集 | テキストフィールド | 何の欄か、打った文字。help には、Enter と Escape で何が起こるか | 別の文字にする。macOS では、押すと Enter |

- 製品が自分で描く部品（11.2）は、動かすつまみごとに 1 つずつある。
- 一覧が開いている間は、その行だけがある。何かを打っている間は、その欄だけがある。ページは、出ているものだけ。
- 頼まれたことは、次のコマ（約 16 ms あと）で、キーで操作したときと同じに行う。ホストには、つかんだ、動いた、離した、の順で届く。マウスで押している間は、何もしない。
- 読み上げソフトがキーを部品に移すと、キーは窓にとどまる。そのあとは Tab・矢印・Enter・Escape が 11.1 のとおりに効き、スペースで押せる。Escape か、マウスで押すと、キーはホストに戻る。ページをめくっても、戻らない。値を変えるためだけに OS がキーを持ってきたときは、次のコマで返す。読み上げソフトがなければ、スペースはいつもホストのもの。
- 読み上げソフトに知らせるのは、キーがどこへ移ったかと、そこで何が変わったか。移らずに動かした物は、結果を 1 回だけ知らせる。ほかの所でオートメーションが動かした値は、知らせない。
- 数として読めないときや、同じ名前の音色がもうあるときは、欄の名前が変わって、それを伝える。
- 読み上げソフトが初めて聞くまでは、何も書かず、何も読み込まない。聞かれたあとは、ホストが終わるまで、プラグインのファイルを読み込んだままにする。渡したものを、読み上げソフトが持ち続けることがあるため。

## 12. 形式ごとの対応

「直接」は VOLUND の口が受け持つもの、「変換」は clap-wrapper v0.16.0 が受け持つもの、「追加」は変換に VOLUND が足すもの。

| 機能 | CLAP | VST3 | AU | AAX |
| --- | --- | --- | --- | --- |
| パラメータと自動化 | 直接 | 直接 | 直接 | 変換 |
| Bypass | 直接 | 直接 | 直接 | 追加 |
| サイドチェーン | 直接 | 直接 | 直接 | 追加 |
| 出力とサイドチェーンを増やす（5.8） | 直接 | 直接 | 直接 | まだ |
| 遅延 | 直接 | 直接 | 直接 | 変換 |
| 残響の長さ | 直接 | 直接 | 直接 | 対応する仕組みがない |
| 作り直しの依頼（7.3） | 直接 | 直接 | 直接 | 追加 |
| 製品が決めた値の記録（7.5） | 直接 | 直接 | 直接 | 変換 |
| 書き出し中の知らせ | 直接 | 直接 | 直接 | 追加 |
| 操作卓のページ | 直接 | なし | つまみのまとまりとして見せる | 追加 |
| ゲインリダクション | 下書き段階の拡張 | なし | なし | 追加 |

つまみの値を 32 ビットで持つ DAW は多い。どの形式でも、読んだ値がそのまま書き戻されたときは、もとの細かい値のままにする。だから、名前の付いた音色（10 章）は、どの DAW でも 1 ビットも違わない。

AU（バージョン 2、種類は `aufx`）の決まり：

| 場面 | すること |
| --- | --- |
| 音の形 | 32 ビット、チャンネルごとに別の場所。入力と出力のチャンネル数が違えば、始めない |
| つまみの値 | CLAP と同じ（段階のないものは 0〜1、段階のあるものは番号）。一覧は番号の順 |
| 描画の直前の知らせの中で動かしたつまみ、時刻を決めて予定した変化と線 | そのブロックの、決められた時刻の次の格子から効く（7.2） |
| 保存 | macOS の決まりの表の `data` に、CLAP や VST3 と同じ中身（9 章）を入れる。ほかの製品のもの、壊れたものは読まず、今の設定を変えない |
| 残響がずっと続く | 3600 秒と答える（無限大は、整数に直すホストで壊れるため） |
| 途中で失敗した（panic） | そのブロックから無音にし、エラーを返す。止めて始め直すと、また鳴る |
| DAW の側にある出荷時プリセットのメニュー（窓には一覧がある。10 章）、1 つの場所での処理 | まだない |

## 13. コマンド

どのコマンドにも `--help`・`--json`・`--quiet`・`--lang en|ja`・`-C <フォルダ>` がある。`volund --version` でバージョンを出す。表示は、`--lang ja` を付けなければ英語。

| コマンド | 主な指定 | すること |
| --- | --- | --- |
| `new <名前>` | `--template`・`--id`・`--maker` | ひな形を作る。種類は 2 章。空でないフォルダには作らない。名前は英小文字で始まる小文字・数字・`-`、64 文字まで |
| `check` | `--all <フォルダ>`・`--break` | 検査 C だけ。10 秒以内 |
| `forge` | `--install`・`--uninstall`・`--target`・`--format`・`--debug`・`--no-window`・`--clean` | cargo でビルドして `build/` に置く（`--debug` は `build/debug/`）。`--install` は、DAW が探す場所にも置く。`check` に落ちたら始めない |
| `live` | `--isolate process\|off`・`--ui`・`--remove` | 差し替えながら開発する |
| `temper` | `--quick`・`--only S01,R03`・`--record` | 検査する。`--quick` は 60 秒以内。`--record` は、今のバージョンの曲と音を残す（15 章） |
| `gather <報告>...` | `--expect linux-x86_64` | `temper` がいくつもの環境で書いた報告を、製品ごとの表に並べる（16 章） |
| `listen` | `--file a.wav`・`--set drive=12`・`--input a.wav`・`--compare <WAV か前のビルド>`・`--out <フォルダ>` | できあがった音か、製品の音を測る（16 章） |
| `repeat <フォルダ>` | `--record`、`--input a.wav`、`--side b.wav`、`--events a.toml`、`--set drive=12`、`--plugin <.clap か .vst3>`、`--out <フォルダ>` | 残した音を、保存した状態から鳴らし直して比べる。別の PC でもできる（16 章） |
| `assets <ファイル>` | `--in <フォルダ>` | 保存した音にどのファイルが要り、ここにそろっているかを調べる（16 章） |
| `look` | `--set drive=12`・`--theme light\|dark`・`--zoom 2`・`--page 2`・`--out <フォルダ>` | 画面を画像にする（16 章） |
| `explain <番号>` | | 原因、直し方、直した例を出す |
| `docs [<言葉>...]` | | 道具に入っている説明書を引く（17.1） |
| `library` | `--target` | 音の部品を、C・C++・Python・Swift などのプログラムから使えるライブラリにする（24 章） |
| `mcp` | `--root` | AI アプリとつなぐ（17 章） |
| `seal` | `--target macos\|windows\|aax`・`--dry-run` | 署名し、確かめる |
| `ship` | `--dry-run`・`--publish` | 配布物を作る |
| `doctor` | | 足りない道具と、入れるコマンドか URL を出す。勝手に入れない |

| 終了コード | 意味 |
| --- | --- |
| 0 | 成功 |
| 1 | 検査に不合格。未実施だけなら 0 |
| 2 | 使い方か設定の誤り（C01・C02・C07 もここ） |
| 3 | 道具か SDK が足りない |
| 4 | ビルドの失敗 |
| 5 | 人の確認が要る |
| 130 | 途中で止めた |

- エラーは標準エラー出力に出す。端末への出力は 60 行まで、続きは `build/log/` に書く。
- `forge` は、変わった所だけを作り直す。途中のものは `build/cargo` に置く。`--clean` で、全部を作り直す。
- 1 つのライブラリに、全部の形式の入口を入れ、同じファイルをそれぞれの形で置く。
- AU（`.component`）は、macOS 用だけにできる。ほかの OS 用しか作らないときは、理由を出して飛ばす。
- できるものに、作った PC のフォルダの場所は入らない。同じバージョンの Rust で作れば、どのフォルダで作っても同じファイルになる（確かめたのは、Linux の PC で作った場合だけ）。
- `forge` を 1 度動かせば、`cargo check` や rust-analyzer も、そのまま使える。
- 検査のホストは、`volund` の中に入っている。プラグインが落ちたり止まったりしても検査が続くように、項目ごとに別のプロセスで動かす。

### 足りないものを探す（`doctor`）

`volund doctor` は、どのフォルダでも、プロジェクトを作る前でも動く。名前で判断せず、道具にバージョンを聞き、`forge` と同じやり方で空のライブラリを組み立てて確かめる。数秒で終わり、作ったものは消す。何も入れず、通信もしない。

| もの | 必ず要るか | ないとき |
| --- | --- | --- |
| Rust 1.91 以上 | 要る | 何も作れない。終了コード 3 |
| この PC 用の標準ライブラリ。macOS では、Apple シリコン用と Intel 用の両方 | 要る | 同じ |
| リンカー：Rust に付いてくる `rust-lld`。`build.linker = "system"` のプロジェクトでは、この PC のもの | 要る | 同じ |
| ほかの OS 用の標準ライブラリ | | `forge --target` で、その OS 用を作れない |
| git | | C03 が、前のコミットと比べられない |
| `clap-validator`、`vst3-validator` | | F01 と F02 は未実施になる |

- 足りないものには、入れるコマンドか、もらえる場所を必ず付ける。コマンドは、それだけで 1 行にする。
- `--json` では、`tools` に 1 つずつ入る：`name`、`state`（`ready` か `missing`）、`needed`、`use`（必ず要るものでなければ、何に使うか）、`found` か `fix`。

### DAW が探す場所に置く（`forge --install`）

`volund forge --install` は、この PC 用に作り、どの形式も今の利用者のフォルダへコピーする。管理者の権限は要らない。そのあと、DAW でプラグインを探し直す。

| 形式 | Windows | macOS | Linux |
| --- | --- | --- | --- |
| CLAP | `%LOCALAPPDATA%\Programs\Common\CLAP` | `~/Library/Audio/Plug-Ins/CLAP` | `~/.clap` |
| VST3 | `%LOCALAPPDATA%\Programs\Common\VST3` | `~/Library/Audio/Plug-Ins/VST3` | `~/.vst3` |
| AU | | `~/Library/Audio/Plug-Ins/Components` | |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/install-ja-dark.svg">
  <img src="../images/figures/install-ja-light.svg" width="760" alt="その名前の所に何もなければ、--install はプラグインを置く。前の --install が置いたものか、plugin.id が同じものなら、置き替える。ほかの人のものなら、何も置かずに知らせる。">
</picture>

- 自分のものでないプラグインは、上書きしない。同じ名前のものがあり、それが前の `--install` で置いたものでも、この `plugin.id` のものでもなければ、何もコピーせずに知らせる。
- 置いたものは `build/installed.txt` に覚えておく。`plugin.name` を変えたら、前の名前のものは取り除く。DAW に 2 つ並ばないようにするため。
- プラグインを開いている DAW では、読み込み直すまで前のもののまま。Windows は使っている間のファイルを放さないので、DAW を閉じるように知らせる。
- `volund forge --uninstall` は、`--install` が置いたものを取り除く。何も作らない。
- `--target` とは一緒に使えない。ほかの OS 用のファイルは、ここでは使えないため。

### ほかの OS 用を作る（`forge --target`）

1 台の PC から、どの OS 用も作れる。Mac も Visual Studio も要らない。

| 名前 | できるもの | 動く所 |
| --- | --- | --- |
| `windows` | x64 | Windows 10 から |
| `windows-arm` | ARM64 | Windows 11 から |
| `macos` | Apple シリコンと Intel の両方が入った 1 つ | macOS 11 から |
| `linux` | x64 | glibc 2.17（2012 年）から |
| `linux-arm` | ARM64 | glibc 2.17 から |

- `--target windows macos` のように、いくつでも並べられる。`all` は 5 つ全部。同時に作る。
- `build/windows/` のように、相手ごとのフォルダに置く。`--target` を付けなければ、この PC 用を `build/` に置く。どちらで作っても、同じ相手なら同じファイルになる。
- 相手の OS 用の標準ライブラリがなければ、終了コード 3 で、入れるコマンド（`rustup target add …`）を出す。勝手に入れない。
- つなぐのに使うのは、Rust に付いてくる道具（`rust-lld`）と、VOLUND が持っている「OS の関数の名前と、それが入っているライブラリ」の一覧だけ。OS の開発キットの中身は使わず、含めない。
- 新しい Rust の標準ライブラリが、一覧にない名前を使うときは、置き場所を推し量って足し、警告で知らせる。製品が使った知らない名前と、計算の関数の名前（6.7）は足さず、エラーにする。
- C や C++ のライブラリを取り込む製品は `build.linker = "system"` にする。音の計算を C・C++・Zig で書くだけなら、要らない（6.9）。そのときは、相手の OS 用につなぐ道具を自分で用意する。
- macOS 用には、動かすのに要る仮の署名だけが付く。配るための署名と公証は `seal` がする（19 章）。
- 検査は、相手の OS の上でする。できたフォルダを `build/` ごと持っていけば、`temper` がその OS の分を見つける。

### 複数の製品を 1 つのファイルに（まとまり）

エフェクトが 10 個でも、ファイルを 10 個にしなくてよい。`volund.toml` に `[plugin]` の代わりに `[suite]` を書いたフォルダは、製品を形式ごとに 1 つのファイルへまとめる。どのホストの一覧にも、1 つずつ出る。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/suite-ja-dark.svg">
  <img src="../images/figures/suite-ja-light.svg" width="760" alt="製品のフォルダは 1 つずつ別のまま、1 つのファイルに入る。VOLUND はその中に 1 つだけで、DAW の一覧には全部の製品が出る。音は、1 つずつ作ったときと同じ">
</picture>

```toml
[suite]
id = "com.example.everything"
name = "Example Everything"
version = "1.0.0"
products = ["first-blade", "../second-blade"]

[formats]
build = ["clap", "vst3", "au"]
```

| 項目 | 意味 |
| --- | --- |
| `suite.id` | 書き方は `plugin.id` と同じ。どの製品の ID とも違うものにする。macOS がファイルを見分けるのに使う |
| `suite.name`, `suite.version` | ファイルの名前と、そのバージョン。製品の名前とバージョンは、製品ごとのまま |
| `suite.products` | 製品のフォルダ。この `volund.toml` からの場所を `/` で区切って書く。ホストには、この順で渡る |
| `formats.build` | 3 章と同じ。製品のほうではなく、こちらに書いたものを作る |

- このフォルダで、`check`・`forge`・`temper` が、いつものオプションと一緒に使える。`look`・`listen`・`check --break`・`temper --record` は 1 つの製品にかけるもの。`-C first-blade` のように選ぶ。
- 製品は、それぞれのプロジェクトのまま。フォルダの中は読むだけで、書くのは、`check` が新しい番号を `volund.lock` に足すときだけ。使ったほかのクレートのバージョンは、まとまりの `volund.toml` の隣の `Cargo.lock` に残る。
- ID も番号も、製品だけのファイルと同じ。片方で保存したプロジェクトは、もう片方でも開く。入れるのは、どちらか 1 つにする。両方あると、DAW に同じ製品が 2 つあることになる。
- VOLUND はファイルに 1 つだけ入る。ひな形の `drive`・`synth`・`delay` は、3 つのファイルなら 3,894 KB、1 つにまとめると 1,335 KB（CLAP、Linux、x64）。
- `check` は、ホストが見分けられない製品がないかも調べる（C04）。
- `temper` は、ファイルの中の製品ごとに全部の検査をかけ、結果に製品の名前を付ける。製品で録音した曲（15 章）は、まとめたファイルでも再生して比べる。`vst3-validator` はいつもファイル全体を見るので、1 度だけ動かす。
- 製品のコードの `env!("CARGO_MANIFEST_DIR")` は、まとまりの中では別のフォルダになる。ソースからの場所で書く `include_bytes!("../sounds/a.wav")` は、どちらでも動く。製品の `Cargo.toml` の `[profile]` は使わない。`build.linker = "system"` の製品が 1 つでもあれば、ファイル全体をその方法でつなぐ。

音の計算を C・C++・Zig で書いた製品（6.9）も入れられる。どれも `volund_core_entry` という関数を持ち、ほかにも同じ名前の関数があるかもしれない。そこで `forge` は、まず 1 つずつ別に組み立て、中の名前の前に、製品ごとの名前を付ける。ソースは何も変わらない。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/named-ja-dark.svg">
  <img src="../images/figures/named-ja-light.svg" width="760" alt="C で書いた 2 つの製品が、どちらも mix という名前の関数を持つ。build.rs が 1 つずつ別に組み立てる。forge が、1 つめの名前の前に volund_p0_、2 つめの前に volund_p1_ を付けるので、互いにじゃまをせず、1 つのファイルに入る">
</picture>

- `build.rs` は、製品のフォルダのコピーの中で動く。いちばん上にある `build/`、`dist/`、`target/`、隠しフォルダは、コピーに入らない。製品のフォルダの外にあるファイルは、絶対パスで書く。
- `build.rs` は、音の計算をオブジェクトファイルのまま `cargo::rustc-link-arg=` で渡す。`volund new` が作るものは、そうなっている。ライブラリ（`.a`、`.lib`）の中の名前は変わらない。だから、2 つの製品に、同じライブラリの違うバージョンを入れない。
- オブジェクトファイルの中の名前は変わる。ライブラリや、`src/lib.rs` に自分で足したコードから、その中の関数を名前で呼ぶことはできない。呼ぶと、その名前が見つからないとリンカーが知らせる。
- ライブラリのフォルダは、`cargo::rustc-link-search=native={CARGO_MANIFEST_DIR}/lib` のように `CARGO_MANIFEST_DIR` から書く。短く書くと、cargo はまとまりのフォルダから探す。
- macOS 向けは、1 つの製品でも、Intel 用と ARM 用の両方を作る。自分で用意するライブラリにも両方を入れる：`cc -arch x86_64 -arch arm64 -c` のあと、`ar` ではなく `libtool -static`。片方だけだと、名前が見つからないとリンカーが知らせる。
- `build.rs` が Rust のコードに渡すもの（`rustc-env`、`rustc-cfg`）は、単独のときと同じように製品に届く。

### ゲームやほかのプログラムのために（`forge --no-window`）

プラグインで音を出すだけで、画面には出さないプログラムには、要らないものが 2 つある。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/windowless-ja-dark.svg">
  <img src="../images/figures/windowless-ja-light.svg" width="760" alt="窓を入れない組み立ては、ふつうの組み立てから窓だけを除いたもの。再生の記憶は、プラグインを動かすプログラムが止められる。どちらでも、音は 1 ビットも違わない">
</picture>

**窓。** `volund forge --no-window` は、描くものを全部抜いて作る。つまみが 6 個の製品で、1,330 KB が 812 KB になる（Linux、x64）。ホストには、窓がないと答える。ほかは変わらない：つまみも、保存したプロジェクトも、音色も、音も同じ。`temper` は窓の検査（U02・U04）を未実施にし、`look` は窓がないと知らせる。できたものは、`build/` の中の、いつもの組み立てと入れ替わる。DAW を使う人に渡す前に、`--no-window` なしで作り直す。

**再生の記憶**（8.3）。プラグインを動かすプログラムは、これを止められる。止めても、曲の位置は渡し続けられるので、テンポに合わせるエフェクトも使える。プラグインから、次の形のものの場所を受け取る：

```c
typedef struct volund_replay {
    void *self;
    void (*set)(void *self, int on); /* 0 で止める */
} volund_replay;
```

| 形式 | どこにあるか |
| --- | --- |
| CLAP | `get_extension()` に、名前 `volund.replay.01` を渡すと返る |
| VST3 | コンポーネントの `queryInterface()` に、16 文字の `volund.replay.01` を ID として渡す。返る物には、`FUnknown` の 3 つのあとに関数が 1 つあり、それが返す |
| AU | プロパティ 64117、グローバル |

`set()` はどのスレッドから呼んでもよく、次に音を始めるときから効く。記憶を止めると、1 回目の再生と同じように、毎回全部を計算する。

### 自分のホストで使う

製品がホストに見せるのは CLAP・VST3・AU で、ホストはほかに何も要らない。[examples/host](../../examples/host) は、窓も音の機器もほかのライブラリも使わない、CLAP 用の小さな Rust のホスト。呼ぶ順番を、どのスレッドで呼ぶかと一緒に一覧にしてある。`volund repeat` のフォルダ（16.3）を鳴らし、音が 1 ビットも違わないかを確かめる。ツールの中のホストは検査用で、今のまま変わらないという約束はない。

### どの音が入ったビルドか（記録）

`plugin.id` とバージョンが同じでも、音の違うビルドはありうる。そこで `forge` は、できたものの隣に記録を置く。`build/First Blade.clap` なら `build/First Blade.clap.json`。ホストは、手元のプラグインの記録と、曲を作ったときの記録を、音を鳴らす前に比べられる。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/engine-ja-dark.svg">
  <img src="../images/figures/engine-ja-light.svg" width="760" alt="音の番号に入るものと、入らないもの。製品のソースとそれが読むファイル、音に届く設定、ほかのライブラリ、VOLUND の音の部分が、1 つの番号 engine にまとまる。名前、説明文、バージョン、窓の見た目、OS と CPU は入らない。Windows 用と macOS 用は、別のファイルだが engine は同じ。">
</picture>

```json
{
  "format": 1,
  "volund": "0.1.0",
  "rust": "rustc 1.91.0 (f8297e351 2025-10-28)",
  "options": { "debug": false, "window": true },
  "file": { "path": "First Blade.clap", "format": "clap", "os": "linux", "cpu": ["x86_64"], "sha256": "5b1c…" },
  "products": [{ "id": "com.example.first-blade", "name": "First Blade", "version": "0.1.0", "engine": "c07e…", "state_format": 1 }]
}
```

| 項目 | 意味 |
| --- | --- |
| `format` | 記録のバージョン |
| `volund`・`rust`・`options` | 何で、どう作ったか。`--debug` なら `debug`、`--no-window` でなければ `window` |
| `file` | このファイルのこと：形式、OS、CPU、中のプログラムの SHA-256。`path` は、記録のある所から見た、そのプログラムの場所 |
| `products` | 中の製品。まとまりでなければ 1 つ。`state_format` は、保存の形式のバージョン（9 章） |
| `engine` | 音を決めるもの全部の番号。形式・OS・CPU が違っても同じ |

`engine` に入るもの：コンパイラが読んだソース（`build.rs` のものと、`include_bytes!` で取り込んだファイルも）、`Cargo.toml`、cargo が取ってきたライブラリの名前・バージョン・チェックサム、`volund.toml` のうち音に届く設定（`[audio]`、`[frame]`、つまみの番号・範囲・曲線・初めの値、段階の名前の並び、ボタンと `[[saved]]` の id）、VOLUND のうち音に関わる部分。名前、説明文、単位、バージョン、プリセット、`volund.toml` の窓の設定は入らない。

2 つの記録から言えること：

| 記録 | 分かること |
| --- | --- |
| `id` も `engine` も同じ | 同じ音のソースから作られている。音が同じだという証明ではない。何も鳴らしていないため |
| `id` は同じで、`engine` が違う | 音を変えうる何かが違う。それでも音は同じかもしれない。ソースのコメントや、自分で描く部品のコードも数に入るため |
| 記録がない、または `sha256` がファイルに合わない | 誰にも分からない。記録がなかった頃のビルドや、あとから変えられたファイルがそう |

- 音が同じかどうかは、鳴らして確かめる（`volund temper` の S14）か、2 つのファイルを比べる（`volund listen --compare` の `first_bit`）。
- 番号に入らないもの：`build.rs` が呼ぶ C のコンパイラ、`RUSTFLAGS`、`build.rs` が cargo に知らせずに（`rerun-if-changed`）読むファイル。
- `--install` は、記録を置かない。プラグインを配るときは、隣に記録も置く。署名するとファイルが変わるので、`sha256` はそのあとで取り直す。
- `--json` の `files` には、`record/clap` のように記録も入る。

## 14. 機械向けの出力

`--json` の形は全コマンド共通。標準出力には、この JSON だけを出す。

```json
{
  "volund": "0.1.0",
  "command": "temper",
  "ok": false,
  "summary": "52 項目中 49 合格、1 不合格、2 未実施",
  "relaxed": [],
  "problems": [
    {
      "code": "R01",
      "severity": "error",
      "title": "音声スレッドでメモリを確保した",
      "where": { "file": "src/lib.rs", "line": 19 },
      "found": "3 回",
      "expected": "0 回",
      "why": "process() の中で Vec の大きさを変えている",
      "fix": "prepare() で必要な大きさを確保しておく",
      "explain": "volund explain R01"
    }
  ],
  "skipped": [
    { "code": "F03", "reason": "auval は macOS にしかない" },
    { "code": "F04", "reason": "VOLUND_AAX_SDK が設定されていない" }
  ],
  "files": { "report": "build/temper/report.json" }
}
```

- `relaxed` には、基準をゆるめた項目と理由が入る。空でないときは、`summary` にも必ず書く。
- `where`・`why`・`fix` は、分かるときだけ入れる。推測で埋めない。
- `code` は検査の番号。番号のないものは `usage`（使い方）・`tool`（道具が足りない）・`compile`・`link`・`cargo`・`file`（読み書き）・`person`（人の確認が要る）・`internal`（VOLUND の不具合）のどれか。
- `temper` は、項目ごとの結果の全部を `build/temper/report.json` に書く。前のときのファイルは先に消すので、途中で終わった回のものは残らない。人が読む形のものは、見た目が決まってから作る。
- 項目は足すことはあっても、消したり意味を変えたりしない。

## 15. 検査項目

### C 設定と番号（7）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| C01 | `volund.toml` の形・型・範囲と、`presets/` の音色（10.4） | JSON Schema と同じ決まりに合う |
| C02 | ID と 4 文字コードの形 | 3.2 のとおり |
| C03 | 番号の互換 | 消えた・変わった番号が 0 |
| C04 | 製品どうしの重なり（`--all`） | 0 |
| C05 | AAX の指定もれ | 分類・チャンネル構成・ページがそろい、短い名前が重ならない |
| C06 | 入れてはいけないもの | AAX の SDK・鍵・`live` で作ったものが 0 |
| C07 | 説明 | すべてのパラメータとボタンに `help` がある |

### S 音（22）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| S01 | ブロックの長さを変えても同じ音（1・7・32・64・480・1024・4096） | 差が −120 dBFS 未満 |
| S02 | 44.1〜192 kHz の 6 つのレート | 全部で S・P に合格。192 kHz と 96 kHz の音の、大きさの差が 3 dB まで |
| S03 | 報告した遅延と、測った遅延 | 差が 0 サンプル。楽器では、鍵を押してから 1 ミリ秒までに鳴り始める。音がまったく出なければ不合格 |
| S04 | 報告した残響の長さ | 測った長さ以上 |
| S05 | `reset()` のあと | 残る音がない。次の音は、新しく作ったときとビット単位で同じ |
| S06 | NaN・∞・極端に大きい入力 | 次のブロックまでに有限の値へ戻る |
| S07 | 無音とごく小さい値での重さ | 普段の 2 倍以内 |
| S08 | 0・1 フレームと、約束より長いブロック | 落ちない、音が同じ |
| S09 | レートとブロック長を変えて入れ直す | 新しく作ったときと同じ音 |
| S10 | 同じ書き出しを 2 回 | ビット単位で同じ |
| S11 | テンポ・拍子・小節位置の異常な値 | 落ちない、時間が 5 倍を超えない |
| S12 | モノ・ステレオ・サイドチェーンなし | 落ちない、有限の値。モノのとき、2 つ目のチャンネルを読まない。サイドチェーンの口を切ったときと、無音が来たときで、差が −120 dBFS 未満 |
| S13 | Mix 0 % と Bypass | 遅延をそろえた原音と −120 dBFS 未満。楽器の Bypass は無音 |
| S14 | 前のバージョンの曲の音 | 記録した音との差が −120 dBFS 未満。コミットした記録が、そのままある |
| S15 | 録音スイッチ | 報告した遅延も、測った遅延も 0 サンプル。`bypass` の製品は原音と同じ |
| S16 | 記憶から返している途中で、つまみと入力を変える | 8.3 の時間のあとは、計算だけで作った音と −120 dBFS 未満 |
| S17 | 途中から再生する | `memory()` 秒のあと（楽器では、先に押していた鍵が離れてからの `memory()` 秒のあと）、最初から再生した音と −120 dBFS 未満 |
| S18 | 記憶から返した音 | 始まりから同じならビット単位で同じ、計算し直した所なら −120 dBFS 未満 |
| S19 | 窓のボタンを押す | 落ちない、有限の値。ブロックの長さを変えても、押したあとの音の差が −120 dBFS 未満。製品が、どのボタンも `cx.pressed()` で聞いている |
| S20 | 指が 1 音だけにすること | 落ちない、有限の値。`audio.mpe` の製品では、1 音を曲げると音が変わる |
| S21 | 出した音符 | ブロックの長さが違っても、2 回目でも、同じ音符が同じサンプルに出る。どの鍵も、押す・離すが交互。ホストが止まったあとに、鳴っているものがない |
| S23 | `history()` サンプル前から始める | その場所から先の全部のサンプルが、初めから鳴らしたときと同じ。つまみを動かさないときも、動かすときも。製品が何も約束しなければ、見ない |
| S24 | `[[output]]` と `[[sidechain]]` を入れたり切ったりする（5.8） | ステレオでもモノでも、落ちない、有限の値。出力を 1 つ切っても、本線のほかの出力は 1 ビットも変わらない。切った出力だけに出て、どこからも聞こえない鍵がない。サイドチェーンを切ったときと無音のときで、差が −120 dBFS 未満。どちらもない製品は、見ない |

### P パラメータと保存（6）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| P01 | 全部の端の値と、乱数の設定 | 有限の値。+24 dBFS を超えない |
| P02 | 保存して読み込む。`[[saved]]` のある製品では、ボタンを 1 つずつ押したあとも | 同じ値、同じ音 |
| P03 | 途中で切れた・1 バイト壊れた・でたらめな保存 | 落ちない。設定が変わらない |
| P04 | 前のバージョンで保存した曲 | すべて開ける |
| P05 | つまみの操作の記録 | 始めと終わりが必ず対になる |
| P06 | 値 → 文字 → 値 → 文字 | 2 つの文字が同じ |

### R 実時間の安全（5）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| R01 | 音声スレッドでのメモリの確保と解放 | 0 回 |
| R02 | 音声スレッドでのロックと待ち（RealtimeSanitizer） | 0 回 |
| R03 | 音声・画面・メインを同時に動かす（ThreadSanitizer） | 競合 0 |
| R04 | メモリ破壊と未定義の動作（Address・UndefinedBehavior） | 0 |
| R05 | 開け閉めを 100 回 | 使うメモリが増え続けない |

### U 画面（6）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| U01 | 開く | エラー 0、外への通信 0 |
| U02 | 部品とパラメータの結び付き | 窓にも `ui.hidden` にもないつまみ 0、窓からはみ出すつまみ 0 |
| U03 | キーボードだけの操作 | すべての値を動かせる。名前がある |
| U04 | 窓の文字（75〜200 %） | 途中で切れた文字・どのパソコンでも読めるとは限らない文字（11.6）・はみ出し・重なり 0。文字だけは `volund check` も先に知らせる |
| U05 | 初回・プリセットなし・エラーの画面 | それぞれ表示がある |
| U06 | 自由な窓（11.4）の、OS ごとの WebView での見た目 | 部品の位置のずれが 1 画素以内 |

### F 形式（5）

| 番号 | 見ること | 合格 |
| --- | --- | --- |
| F01 | clap-validator | 不合格 0 |
| F02 | Steinberg の VST3 validator | 不合格 0 |
| F03 | auval（macOS） | 成功 |
| F04 | AAX の記述（SDK があるとき） | 番号・分類・構成が `volund.lock` と同じ |
| F05 | Pro Tools の確認表 | 人が記録し、全部に結果がある |

`--quick` は C 全部と、S01・S03・S06・S14・S15・S16・S19・S20・S21・S23・S24・P02・P03・P04・R01・U01・U02・F01。

### 測り方

結果の読み方に関わるものだけを書く。

- 検査のホストは、いつも本当の曲の位置と、本物の DAW と同じつまみの送り方で鳴らす。設定は、初めの値と、全部のつまみが動く乱数の設定。
- 差は、出力どうしの差の最大値を 0 dBFS = 1.0 で表す。
- S02：48 kHz で落ちた項目は、その番号だけを知らせる。音の比べは、1/3 オクターブごとの大きさと、鳴り始め・止んだあとの 0〜640 ms の区切りごとの大きさで行う。サンプルレートを決め打ちした係数や長さが見つかる。
- S03：1 サンプルの音を入れたときと、入れないときの差から読む。残響のように広がって読み取れない製品は未実施。
- S04：止める直前の大きさから 80 dB 下がるまで。最長 120 秒。
- S06・P01：共通の枠が無音に変えて隠した壊れた値も、不合格にする（ホストに知らせる口があるのは CLAP だけ）。P01 は 1/1000 dB に丸めて比べる。
- S07・S11：CPU の時間を何度も測り、最小値で比べる。基準を超えたら、PC がほかの仕事で忙しいだけかもしれないので、答えの動きが 3 秒のあいだ 1 % 未満になるまで測り直す（長くても 20 秒）。
- S14：差は最大値でなく、曲を 32 に分けた区間ごとの平均の大きさ。音そのものは残していないので、およその値になる（区間ごとでは 10 dB ほど外れることがある）。基準に届かなくても、1 ビットでも違えば、結果に大きさを書く。
- S16・S18：音符の入力か出力がある製品は、検査用の音を流す前に未実施とする。記憶を必ず使う 1 個と、計算だけの 1 個に、同じ音とつまみを通して比べる。覚えた音に移るのは、その先が `memory()` の 2 倍より長く続いていると分かったときなので、それより長い曲を流す。つまみが動くと `memory()` が曲の途中で伸びる製品では、伸びている間は覚えられないので、2 回目もそこは計算し直した所になる（8.3）。記憶から音を返さなかったときは未実施。
- S17：音符の出入りにかかわらず、計算だけで最初からの音と途中からの音を比べる。
- S16〜S18 共通：VOLUND で作っていない製品、`write()` でつまみを動かす製品、`memory()` が 30 秒を超える製品は未実施。
- S19：1 つずつ、全部を 1 度に、同じものを続けて 3 回、休んでいる間に全部、の順に押す。ブロックの長さは 7・480・4096。ボタンのない製品と、VOLUND で作っていない製品は未実施。R01 でも、鳴らしながら 1 つずつ押す。
- S20：鍵を 1 つ押したまま、高さ・押す強さ・すべらせを 1 つずつ動かす。高さは、聞こえなければならない。残りの 2 つは、使っているかを結果に書く。`audio.mpe` のない製品は未実施。ある製品では、ほかの検査（S14 のほか）で流す曲でも、指が動く。
- S21：鍵を押しながら 1.5 秒、離して 0.5 秒。速さ 120、設定 4 通り。ブロックは 480・1・64・4096 サンプルと、0 も混ざる変わる長さ。そのあとホストを止める。音符を 1 つも出さない製品は不合格。`note-effect` では、音を比べる検査を飛ばす。無音どうしを比べると、何も見ないまま合格になるため。
- S23：初めの設定と、乱数の設定 4 通り。大きい音、小さい音、無音が順に来るので、たいていの場所の直前に大きい音がある。グリッドの 3 つのマスから始め、ブロックは 480、1、4096・33・7 サンプル。`history()` が 30 秒より長い製品と、自分でつまみを動かす製品は見ない。
- S24：初めの設定と、乱数の設定 2 通り。太鼓は鍵ごとに違うので、24〜96 の鍵を順に押す。消える音を見つけるために、そのあと鍵を 1 つずつ、無音から鳴らし、全部の出力を入れたときと切ったときを比べる。ほかの検査は、全部の出力をまとめて聞き、全部のサイドチェーンに雑音をつなぐ。
- P03：壊れていても、保存した値がそのまま戻ったものは合格とする。
- R05：50 回目から後で、毎回増え続けたら不合格。
- U04：窓に描いた文字の全部を、場所と一緒に読み戻す。値は、初めの値・両端・途中の 2 か所・どの段階も。どのページも、開いた一覧も見る。重なりは、違う部品どうしだけ。
- F01：つまみが Bypass だけの製品では、`param-set-events` と `param-set-no-cookies` を数えない。この 2 つは、いつも今と同じ値を送って「変わらない」と言うので、どんな製品でも通らない。
- F03：macOS は、決まったフォルダにある AU しか開かない。そこで `temper` は、ビルドを `~/Library/Audio/Plug-Ins/Components` に置き、`auval` を動かし、また取り除く。同じビルドがもうあれば、そのまま残す。別のビルドがそこか、全員用のフォルダにあれば、何も触らず、未実施にする。`volund forge --install` で新しくできる。macOS は前にあったビルドを覚えていて、`auval` はそちらを合格にしてしまう。そこで、一覧を持つプログラム `AudioComponentRegistrar` を先に止める。ひとりでにまた動き出し、フォルダを読み直す。見るのは 1 度に 1 つだけ。
- 1 回の呼び出しが 10 秒、1 項目が 600 秒を超えたら、終わらないとみなして打ち切る。
- `temper.allow` でゆるめられるのは、基準が 1 つの数の項目だけ。

### 前のバージョンの曲の記録（S14・P04）

直したつもりのない音の変化と、開けなくなった曲を、公開する前に見つける。

- 公開するときに `volund temper --record` を実行し、できた `tests/states/0.1.0.toml` をコミットする。1 つのバージョンで 5 KB ほど。
- 中身は 4 曲。初めの設定、乱数の設定が 2 つ、鳴らしながらつまみを動かすもの。保存データ（9 章）と、つまみの動きと、鳴らした音の指紋が入る。
- 鳴らすのは、雑音 1 秒と無音 1 秒。44.1・48・96 kHz のどれか。遅延が変わったときは、報告した分をそろえてから比べる（つまみの効く位置が音に対してずれれば、違う音になる）。
- 指紋は、全部のサンプルから作ったハッシュと、32 の区間ごとの 4 つの数。音そのものは残さないが、1 ビットでも違うかと、違いのおよその大きさと場所が分かる。どの OS と CPU で残しても、同じ指紋になる（6.7）。
- 次からの `temper` は、残してある全部のバージョンの曲を、今のプラグインで開いて（P04）、鳴らして比べる（S14）。つまみを足した製品では、足したつまみは既定値になる。
- **コミットした記録を守る。** コミットする前は、何度でも残し直せる。git を使っていないフォルダでは、手元の記録を全部守る。守っている記録が、手で直されたり消されたりしたら、S14 で止める。
- 音を変えるときは、`version` を上げてから残す。守っているバージョンの音は、そのバージョンのままでは変えられない。
- 前のバージョンの曲の音まで変わるときは、変わる曲の一覧を出して、終了コード 5 で止まる。対話できる端末で、製品名を打ち込んだときだけ、指紋を新しい音のものに替える。曲はそのまま残る。
- 基準に届かない小さな違いでは、前の指紋を替えない。少しずつずれていっても、初めの音と比べ続けるため。
- S10・P01・P04 に落ちる製品は、残さない。

## 16. listen と look

### 16.1 listen

使い方は 2 つ。`--file` は、何で作ったものでも、できあがった音を測る。`--file` がなければ、製品に音を通す（この節の最後）。どちらも、良し悪しは判断しない。測った結果だけを返すので、何が見つかっても終了コードは 0。

`volund listen --file a.wav` は、プロジェクトがなくても、どのフォルダでも動く。`--compare b.wav` を付けると、2 つ目のファイルの違う所も返す。読めるのは 1 か 2 チャンネル、8〜768 kHz の WAV で、16・24・32 ビットと、32・64 ビットの浮動小数点。

| 何を | `--json` の名前 | 測り方 |
| --- | --- | --- |
| ファイル | `file` | サンプルレート、チャンネル数、形（`format`）、長さ（サンプルと秒）。`header_samples` は見出しに書かれた長さ（書かれていなければ `null`）、`rest_bytes` は終わりの、1 サンプルに足りないバイトの数 |
| 大きさ | `level` | 全体の `lufs`、一番大きい 3 秒の `loudest_lufs`、サンプルの間の頂点 `true_peak_dbtp`、`peak_dbfs`、`rms_dbfs` |
| 時間ごとの大きさ | `parts` | 全体を 32 に等しく分け、それぞれの始まりと `rms_dbfs`・`peak_dbfs` |
| 高さ | `octaves_db` | 31.5 Hz から 16 kHz まで、10 オクターブの強さ |
| 左右 | `sides` | `left_dbfs`・`right_dbfs` と、そろい方 `alike`（1 は同じ、0 は無関係、−1 は逆） |
| 指紋 | `print` | 全部のサンプルが同じときだけ、同じになる |
| 急な段差 | `steps` | 1 サンプルの前と後ろがつながらない。プチッという音 |
| くり返す角 | `edges` | 50 ms の中でくり返す段差。のこぎり波や四角い波か、ブロックごとに出る傷。いつもの間隔も返す |
| 音切れ | `gaps` | 音の途中の、1 ms から 1 秒までの無音 |
| 無音 | `silences` | 両方のチャンネルが 1 秒以上無音の所。始めと終わりも |
| 振り切れ | `clips` | 波がぶつかって、ファイルの一番高い（低い）値にちょうど 3 サンプル以上とどまる所。`over` は、0 dBFS を超えたサンプルの数 |
| 直流 | `dc` | どの 1 秒でも同じ側にずれているとき、真ん中が 0 からどれだけ離れているか。そうでなければ 0 |
| 数でない値 | `not_numbers` | 数を数え、0 として測る |

- `steps`・`gaps`・`silences`・`clips`・`not_numbers` には、`count` と `list` がある。`list` は初めの 100 個で、それぞれに `at_sample`（最初のサンプルが 0）・`at_s`・`channel`（`left`・`right`・`both`）が付く。1 チャンネルのファイルでは `left`。
- 段差と数えるのは、−50 dBFS と、まわりの大きさの 10 分の 1 のどちらよりも大きく、傾きの変化より大きく、前後 1.5 ms のほかのどれよりも 4 倍大きいとき。あとの 5 ms と 20 ms の音が、どちらも前の 1.5 倍以上大きければ、太鼓のような音の始まりとみなして、知らせない。
- だから、同じくらい鋭い雑音やシンバルが鳴っている間のプチッは見つからない。大きな音が始まる、ちょうどその瞬間のものも見つからない。私たちの見本では、低音に入れた段差の 97 %、和音では全部、太鼓の入った曲では約半分を見つけた。知らせた場所は、どれも正しかった。同じブロックが 2 回鳴ったときも、端がつながっていれば見つからない。
- 3 分のステレオで、5 秒以内。
- 録音が途中で切れたときのように、見出しより早く終わるファイルは、ある所までを測る。足りないことは、要約で知らせる。見出しの長さが 0 のときと、2 GiB か 4 GiB ちょうどから 64 KiB 下までで、ファイルがそこに届かないときは、長さが書かれていないものとして読む。パイプに書き出すソフトが、そう残すため。
- JSON には、∞ と、数でない値を表す数がない。どのコマンドも、`--json` にはそれを書かず、`null` にする。

`--compare` を付けると、2 つ目のファイルがどう違うかを `difference` で返す。サンプルレートとチャンネル数は、そろっていること。

| `difference` の中 | 意味 |
| --- | --- |
| `same` | 全部のサンプルと長さが同じ |
| `samples`, `header_samples`, `rest_bytes` | 2 つ目のファイルの長さ。`file` と同じ |
| `first_bit` | 最後の 1 ビットまで見て、初めて同じでないサンプル（`at_sample`・`at_s`・`channel`）。ずれを戻す前に、どんなに小さい差でも見つける。`same` なら `null`。そこまでは同じで、片方のファイルがそこで終わるときは、`ended` が `first` か `second`。それ以外は `null` |
| `shift_samples` | 同じ音が、2 つ目のファイルで何サンプル遅れて来るか。16,384 サンプルまで。この下は、戻してから測る |
| `both_samples` | 戻したあと、両方にあるサンプルの数。この下は、そこだけを測る |
| `missing_samples`, `extra_samples` | 1 つ目だけにある分と、2 つ目だけにある分。両方にある所の、前（`before`）と後ろ（`after`） |
| `alike` | そこでの似かた。1 は同じ形。0.5 より小さければ別の音とみなす |
| `largest_dbfs`, `at_sample`, `at_s`, `channel` | 一番大きな差と、1 つ目のファイルでの場所 |
| `first_sample` | 差が初めて −120 dBFS を超える所 |
| `rms_dbfs`, `louder_db` | 差の大きさと、2 つ目がどれだけ大きいか |
| `not_numbers` | 2 つ目のファイルにある、数でない値と、その中での場所。1 つ目の分は、上の `not_numbers` |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/laid-ja-dark.svg">
  <img src="../images/figures/laid-ja-light.svg" width="760" alt="2 つのファイルの重なり方 5 つ。2 つ目が遅れて来るとき、1 つ目が始まる前の分が、ずれ。早く終わるときは、1 つ目の残りが足りない分。数でない値は、どちらのファイルでも 0 として比べ、あることを知らせる。空のファイルには、比べられる所がない。同じでない最初のビットは、このどれよりも前に、ファイルのままで探す。">
</picture>

2 つのファイルの違い方ごとに、何と答えるか：

| 2 つ目のファイル | `same` | `shift_samples` | `alike` | 言葉では |
| --- | --- | --- | --- | --- |
| 全部のサンプルが同じ | `true` | 0 | 1 | 全部のサンプルが同じ |
| 同じ音で、遅いか早い | `false` | ある | 1 | どれだけずれているか。そのほかは同じ |
| 同じ音で、早く終わるか、長く続く | `false` | ある | 1 | 重なるサンプルの数と、足りない分か長い分 |
| 大きさが違うか、違う所がある | `false` | ある | 0.5 以上 | 一番大きな差と、その場所 |
| どちらかに、数でない値がある | `false` | 0 だったときと同じ | 0 だったときと同じ | 0 だったときと同じ。それぞれにいくつあるかも |
| 別の音 | `false` | ない | 0.5 より小さい | 別の音。長さが違えば、それも |
| どちらかに、サンプルがない | `false` | ない | `null` | 比べられる所がない |
| どちらにも、サンプルがない | `true` | ない | `null` | 比べられる所がない |

`same` と `first_bit` は、読んだままのサンプル（32 ビット浮動小数点）を見て、ほかは音を見る。だから、数でない値の代わりに 0 があるファイルは、音が同じでも `same` ではない。`missing_samples` と `extra_samples` は、`shift_samples` があるときだけ付く。ないときは、2 つがどう重なるか、誰にも分からないため。

図は `build/listen/<ファイルの名前>.png` に、`--out` があればそのフォルダに置く。左から右までで、ファイルの全体。上がチャンネルごとの波、その下が高さごとの強さで、下が 20 Hz、上が 20 kHz。段差・音切れ・振り切れ・数でない値の所に、赤い線が入る。すぐ隣に続く所では、線は両端だけで、その間は波の下に赤い帯が入る。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/listen-ja-dark.svg">
  <img src="images/figures/listen-ja-light.svg" width="760" alt="5 つの傷と、正常な音との見分け方。段差はつながらないが、太鼓の始まりは折れ曲がるか、大きくなるだけ。音切れは大きいまま止まるが、音の終わりは消えていく。振り切れは平らな所にぶつかるが、ゆっくりした波は曲がって戻る。直流は、どの 1 秒でも同じ側に寄っている。ずれは、2 つのファイルを重ねると分かる。">
</picture>

**製品の音。** `--file` がなければ、できあがったプラグインに音を通す。先に `volund forge` が要る。`--set drive=12 shape=Hard` で、`look` と同じように、つまみを既定と違う値にできる。48 kHz で鳴らし、ひな形なら 1〜2 秒で終わる。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/probe-ja-dark.svg">
  <img src="../images/figures/probe-ja-light.svg" width="760" alt="製品に入れる 6 つの音と、出た音から読み取るもの。1 kHz からは音量・歪み・倍音。31 の高さの音からは周波数特性。高い音からは、サンプルレートの半分で戻ってくる倍音、つまり折り返し雑音。1 サンプルの音からは、遅延と残響。小さい音から大きい音、また小さい音からは、アタックとリリース。無音からは、製品が出す雑音。">
</picture>

| 何を | `--json` の名前 | 測り方 |
| --- | --- | --- |
| 設定 | `settings` | 全部のつまみと、画面に出る形の値 |
| 大きさ | `level` | −18 LUFS のピンクノイズを 6 秒：`in_lufs`・`out_lufs`・`true_peak_dbtp` |
| 左右 | `sides` | そのノイズの左右の似かた。通す前（`in_alike`）と後（`out_alike`） |
| 歪み | `sine_1k_-18`, `sine_1k_-6` | −18 と −6 dBFS の 1 kHz：`out_dbfs`、2〜10 倍音の `harmonics_db`、それを合わせた `thd_percent`、そのほかに出たもの全部の `rest_db`。元の音から何 dB 下かで表す |
| 周波数特性 | `response_db` | −18 dBFS のサイン波を 31 の高さで。1 オクターブに 3 つ。絵は 1 オクターブに 12。ただし、音が 0.5 秒より長く続く製品では 3 つのまま |
| 折り返し雑音 | `alias_db` | −6 dBFS の 7 kHz：サンプルレートの半分を超える倍音（60 倍まで）が、折り返した所に出る音 |
| 相互変調 | `intermod_db` | −12 dBFS の 19 kHz と 20 kHz：そこから出てくる 1 kHz |
| 遅延 | `latency_samples` | 製品が報告した値 |
| パルス | `pulse` | 0.5 の 1 サンプル：何かが出た所（`first_sample`）、一番大きい所（`largest_sample`）、残りが 60 dB 下がる所（`falls_60_db_ms`。20 秒を超えたら `null`）、5 ms 以上離れた強い所を 8 つまで（`arrivals`）。報告している遅れの分も数える。10 サンプルに 1 つしか使わない製品のように何も出なければ、数は `null` |
| 大小 | `swing` | −30 から −6 dBFS へ急に上げ、また戻す 1 kHz：それぞれを何 dB 上げ下げしたか（`quiet_db`・`loud_db`）と、dB で 63 % まで動く時間（`attack_ms`・`release_ms`） |
| 雑音 | `noise_dbfs` | 無音を入れたときに出る音 |

- `null` は、何もないという意味。無音か、元の音の −120 dB に届かないもの。時間は、測れる変化がなければ `null`。
- 倍音は、隣の周波数から飛び出しているときだけ数える。だから、音が揺れる残響やコーラスを、歪みと取り違えない。
- 楽器には音符を弾く。`notes` は鍵 45・57・69・81 を 1 秒ずつ押したもの：`wanted_hz`、出た高さ（`hz` と、ずれの `cents`）、`out_dbfs`、大きさの 63 % に届くまでの `attack_ms`、60 dB 下がるまでの `release_ms`、`harmonics_db`。`level` と `sides` は、和音を 6 秒弾いたもの。
- `note-effect`（5.7）には、ド・ミ・ソの和音を 2 秒押さえる。速さ 120、曲の頭から。`sent` は、出した音符の全部：`at_ms`・`key`・`channel`・`force`、離すまでの `long_ms`（離さなければ `null`）。絵はない。

絵は `spectrum.png`（製品を通した 1 kHz。楽器なら A4 の音）と `response.png` の 2 枚で、`build/listen` か `--out` のフォルダに置く。

ひな形の `drive` での出力（一部を省いた）：

```json
{
  "volund": "0.1.0",
  "command": "listen",
  "ok": true,
  "summary": "1 kHz で +11.5 dB、歪み 1.928 %（一番強いのは 3 倍音、−34 dB）。折り返し −29 dB",
  "files": { "spectrum": "build/listen/spectrum.png", "response": "build/listen/response.png" },
  "settings": { "drive": "12.0 dB", "tone": "12.0 kHz", "shape": "Soft", "volund.mix": "100%" },
  "rate": 48000,
  "level": { "in_lufs": -18.0, "out_lufs": -7.95, "true_peak_dbtp": -0.32 },
  "sine_1k_-18": { "in_dbfs": -18.0, "out_dbfs": -6.54, "thd_percent": 1.9281, "harmonics_db": { "2": null, "3": -34.3 }, "rest_db": null },
  "response_db": { "20": 11.48, "1000": 11.46, "20000": 7.99 },
  "alias_db": -29.37,
  "intermod_db": -31.06,
  "latency_samples": 0,
  "pulse": { "first_sample": 0, "largest_sample": 0, "falls_60_db_ms": 0.083 },
  "swing": { "quiet_db": 11.94, "loud_db": 6.94, "attack_ms": 0.0, "release_ms": 0.0 },
  "noise_dbfs": null
}
```

`--input a.wav` は、渡した音を製品に通す。出た音は `build/listen/a.wav` に書き（32 ビットの浮動小数点。遅延を取り、終わったあとも鳴っている分を含む）、できあがった音と同じように、`--file` と同じ名前で測る。`difference` は、入れた音との違い。比べる前に、入れた音に無音を足して長さをそろえるので、終わりの余りのことは言わない。

`--compare old.clap` は、前のビルドでも同じことをして、違う所を `differences` に足す：`what`・`before`・`now` で、違いの大きい順。dB でないものは、何倍になったかで比べる。だから、音を変える前に、`build/` の `.clap` を写しておく。

### 16.2 look

できたプラグインに自分の画面を描かせて PNG にし、部品の一覧を返す。DAW も画面のある PC も要らない。先に `volund forge` しておく。

| 指定 | 内容 |
| --- | --- |
| `--set drive=12 shape=Hard` | つまみの値。書かなければ既定値 |
| `--theme light\|dark` | 地の色。書かなければ両方 |
| `--zoom 2` | 大きさ。0.5〜4 |
| `--page 2` | 何ページ目か。`[[page]]` の名前でもよい。書かなければ 1 |
| `--places` | いまの並びを、`[[place]]` の形で `places.toml` にも書き出す。そこから動かして始められる（11.2）。`volund.toml` に `[[place]]` がもうあれば使えない |
| `--out <フォルダ>` | 置く場所。書かなければ `build/look` |

`--json` の `parts` は、部品ごとの `kind`（11.1 の名前）・`param`（ID。メーターなら `readout`、ボタンなら `action`、自分の部品なら `own` と `params`）・`page`（何ページ目か。どのページでも見えるものは `null`）・`name`・`text`（今の文字。メーターとボタンにはない）・`x`・`y`・`width`・`height`（窓の中で見える場所。等倍での画素）・`scale`（描く大きさ。`[[place]]` の `scale` か、全部を `ui.size` に収めるための倍率）。枠の行は `names`。絵の大きさは `width`・`height`。

`words` は、描いた文字の全部。絵を見なくても、何がどこに読めるかが分かる。1 つごとに `text`（描いたとおりの文字）・`of`（部品の ID。製品の名前とページの名前では `null`）・`x`・`y`・`width`・`height`（大文字の上から、文字の下の線まで。等倍での画素）・`cut`（入りきらずに切れていれば `true`）・`missing`（VOLUND にもこのパソコンにもなく、この絵で □ になった文字の数）。切れた文字と □ は U04 の警告、窓からはみ出した部品は U02 の警告としても知らせる。

メーターがあれば、見本の音（太鼓と 3 つの高さの音を 3 秒）を製品に通して、その終わりの様子を描く。何度描いても同じ絵になる。

### 16.3 repeat

製品で鳴らした音を 1 つ、それを決めるもの全部と一緒にフォルダへ残し、新しいプロセスで鳴らし直す。別の人が別の PC で、製品が同じ音になるかを確かめられる。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/repeat-ja-dark.svg">
  <img src="../images/figures/repeat-ja-light.svg" width="760" alt="残した音を鳴らし直す流れ。フォルダには、保存した状態、通す音、つまみの動きと音符がある。3 つとも、新しいプロセスで作ったばかりの製品に入れる。出た音を、フォルダの中の音と比べる。次に、同じ製品を別の設定で鳴らし、状態を読み直してもう 1 度鳴らして、1 回目と比べる。">
</picture>

```bash
volund repeat take --record --input a.wav --events events.toml --set drive=12   # フォルダ take を作る
volund repeat take                                                              # 鳴らし直して比べる
volund repeat take --plugin "First Blade.clap"                                  # このプラグインで。製品のフォルダは要らない
```

`--record` は、入れた音の写し（`input.wav`、`side.wav`）、出た音（`output.wav`。32 ビット浮動小数点で、ホストが受け取るまま。遅延と余韻も入っている）、`repeat.toml` の入ったフォルダを作る。書くのは、空か新しいフォルダだけ。`--record` がなければ何も書かない。`--out` を付けたときだけ、いま出た音を残す。今あるファイルには上書きしない。

| `repeat.toml` の項目 | `--events` の項目 | 意味 |
| --- | --- | --- |
| `format` | | この形式のバージョン。1 |
| `id`・`version`・`engine`・`plugin` | | 製品、そのバージョン、どの音が入っているか（13 章。分からなければ空）、`clap` か `vst3` |
| `state` | | 製品が保存したもの（9 章）。Base64 |
| `input`・`side`・`output` | | このフォルダのファイル。`side` はサイドチェイン。`output` がなければ、比べるものがない |
| `rate` | | サンプルレート。入れる音のもの。なければ 48000 |
| `blocks` | 書ける | ブロックの長さ。順に使い、終わったら最初に戻る。書かなければ `[512]`。4096 まで |
| `from`・`tempo`・`meter` | 書ける | 曲のどこから始まるか（サンプル）、テンポ、`[3, 4]` のような拍子。書かなければ 0、120、`[4, 4]`。曲は再生中 |
| `moves` | 書ける | `[サンプル, つまみ, 値]` を時刻の順に。サンプルは 1 から。つまみは `volund.lock` の番号。製品のフォルダなら、`--events` には `id` でも書ける。値は 0〜1 の位置か、何段目か（0 から）。ちょうどそのサンプルで、その値に飛ぶ |
| `notes` | 書ける | `[サンプル, 鍵, 強さ]`。1 番目のチャンネル。強さ 0 は鍵を離す |
| `length` | 書ける | 音の入力がない製品で、どれだけ鳴らすか（サンプル） |
| `tail` | 書ける | そのあと、どれだけ続けるか。書かなければ、製品の言う長さ（20 秒まで） |
| `lead` | 書ける | 最初の何サンプルを、鳴らすだけで比べないか。書かなければ 0 |

入らないもの：ペダル、ピッチベンド、指ごとの動き、窓、途中で変わるテンポ、ほかのプラグイン。プラグインのつなぎ方は DAW が残す。音を出さない製品（5.7）は残せない。

| `result` | 終了コード | 意味 |
| --- | --- | --- |
| `recorded` | 0 | フォルダを作った |
| `same` | 0 | `lead` よりあとの全部のサンプルが、1 ビットも違わない |
| `different` | 1 | どこがどれだけ違うかは `difference`（16.1 の 2 つのファイルと同じ）。`first_bit` が、最初に違うサンプル |
| `not_compared` | 0 | 鳴らせたが、フォルダに `output` がない。または、どちらの音も無音 |
| `cannot_play` | 1 | 違う製品、読めない状態、製品にないつまみ、合わないサンプルレート |

- スイートは、1 つのファイルに製品が 2 つ以上ある。`--record --plugin` では、どれかを `--id` で選ぶ。そのあとは、フォルダに書いてある。
- 鳴らす前に、プラグインと状態が `id` の製品のものかを確かめる。見分けられるのは VOLUND で作った製品だけなので、ほかは断る。
- `sources` は、音のソースが記録したときと同じか（`same`）、違うか（`different`）、分からないか（`unknown`）（13 章）。原因を探すためのもので、合否には使わない。
- `reloaded`：同じ製品を、別の設定でノイズを通したあと、止めずに状態を読み直し、リセットして、もう 1 度同じように鳴らす。1 回目と違えば（`different`）、音を決めるもののどれかが、保存も消去もされていない。終了コードは 1。`restart` の付いたつまみは、このとき動かさない。
- `silent` は、`lead` よりあとが無音だけのときに `true`。無音なら、製品が何をしても同じになってしまう。
- 再生の記憶（8.3）は使わない。製品の `Job` は、書き出しのときと同じく、答えを待つ。
- フォルダは、誰から来たものか分からない。中に書けるのは、そのフォルダの中のファイル名だけ。フォルダに書いてあるからといってプラグインを開くことはなく、どこにも何も送らない。

### 16.4 gather

いくつもの環境での結果を、製品ごとの表に並べる。`temper` が調べるのは 1 台の PC の中だけ。CI では、マシンごとに報告が 1 つずつできる。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/gather-ja-dark.svg">
  <img src="../images/figures/gather-ja-light.svg" width="760" alt="いくつもの環境の結果を並べる流れ。環境ごとに、自分の報告を書く。どこかで検査に落ちていれば、その製品は「不合格」。そうでなければ、音のソース、曲、環境、形式が全部そろっていて、同じものについての報告かを調べる。そうでなければ、または曲を見ていなければ、「決められない」のまま。残りは、どの環境でも曲が 1 ビットも違わなければ「1 ビットも違わない」、そうでなければ「許した差の中」。">
</picture>

```bash
volund temper                                             # どの環境でも動かし、build/temper/report.json を取っておく
volund gather reports/ --expect linux-x86_64 macos-aarch64 windows-x86_64
```

並べて書くのは、報告かフォルダ。フォルダなら、その中と、中のフォルダにある報告を全部読む。ほかのファイルは読み飛ばす。`--expect` には、そろっているはずの環境を `<OS>-<CPU>` で書く。書かなければ、ほかの報告から分からないかぎり、足りないことに気づけない。

| 製品の `result` | 意味 |
| --- | --- |
| `bit_identical` | どの環境でも、どの形式でも、記録した曲（S14）が 1 ビットも違わず、落ちた検査もない |
| `within_limit` | 落ちた検査はないが、曲が「許した差の中」だった所がある |
| `failed` | どこかで検査に落ちた。ほかに足りないものがあっても、こうなる |
| `undecided` | 決められない。理由は `reasons` にある |

| 理由の `kind` | 意味 |
| --- | --- |
| `failed` | どの検査が、どこで落ち、何が見つかったか |
| `missing` | ほかにはある環境・形式・検査がない。または、読めない報告がある |
| `unidentified` | どの音のソース（`engine`、13 章）か、どの曲についての報告かが書かれていない |
| `other_source`、`other_songs` | それが環境によって違うので、同じものの結果になっていない |
| `twice` | 1 つの環境の報告が 2 つある |
| `skipped` | S14 を見ていない。まだ何も記録していないときなど |

- 終了コードは、全部の製品が `bit_identical` か `within_limit` のとき、または理由が `skipped` だけのとき 0。ほかは 1。
- `runs` には、環境・形式・サンプルレートごとに 1 行ずつ入る。合格の数、落ちた検査、見ていない検査とその理由、曲の結果。人に見せるのは、曲の結果がある行と、落ちた検査がある行だけ。
- 読めない報告が 1 つでもあると、全部の製品が `undecided` になる。どの製品の報告だったのか、分からないから。
- このために、`report.json` には、どこの、何についての報告かを書く。`system` と `cpu`、`formats`（この環境にあるはずの形式の全部。ビルドしていないものも入る）、`products` の中に `id`・`version`・`engine`・`songs`（`tests/states/` の記録全部から作った 1 つの番号）。`engine` は、どの形式でも同じときだけ書く。S14 の結果の `same` は、`bits`（1 ビットも違わない）か `limit`（許した差の中）。

### 16.5 assets

`[[file]]`（6.6）を使う音は、録音も一緒にないと、別の PC では同じに鳴らない。`assets` は、保存した音にどのファイルが要り、それぞれがどうなっているかを言う。製品もプロジェクトも要らない。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/needed-ja-dark.svg">
  <img src="../images/figures/needed-ja-light.svg" width="760" alt="保存した音が挙げるファイルを、製品なしで 1 つずつ探す。元の場所に同じ中身があれば、そのまま。同じ中身が --in のフォルダにあれば、移動した。選び直しが要る。元の場所に別のものがあれば、中身が違う。どこにもなければ、見つからない。一覧に載るのは、名前と長さと SHA-256 で、フォルダの場所は載らない">
</picture>

```bash
volund assets kick.vstpreset                 # 全部そろっているか
volund assets kick.vstpreset --in samples/   # 移動したものを、このフォルダとその中から探す
```

`<ファイル>` は、製品が保存したデータ（9 章）が中に入っているものなら何でもよい。そのままでも Base64 でもよく、前後に別のものがあってもよい：DAW のプリセットやプロジェクト、`repeat.toml`。中にあるものを全部、1 回ずつ見つける。圧縮したプロジェクトは読めないので、音をプリセットとして保存する。

| `state` | 終了コード | 意味 |
| --- | --- | --- |
| `same` | 0 | 元の場所に、保存したときの中身のままである |
| `moved` | 0（注意つき） | 同じ中身が `--in` のフォルダにあり、`now` がその場所。選び直すまで、製品は無音 |
| `changed` | 1 | 同じ場所に同じ名前の、別のものがある |
| `missing` | 1 | そこにない |
| `unreadable` | 1 | そこにあるが開けないので、比べていない |
| `unknown` | 0（注意つき） | そこにあるが、読み終わる前に保存した音なので、比べるものがない |

`--json` には `products` があり、それぞれに `id`・`version`・`files` がある。同じ一覧を CLAP からも聞ける：`get_extension()` に `volund.assets.1` という名前を渡すと、これが返る。

```c
typedef struct volund_assets {
    void *self;
    uint32_t (*list)(void *self, char *to, uint32_t room); /* 長さ。終わりの 0 は数えない */
} volund_assets;
```

`list` は JSON（`{"files":[…]}`）を、UTF-8 で、終わりに 0 を付けて書く。`room` に入りきらなければ何も書かない。返った長さより大きい場所を用意して、もう一度呼ぶ。ファイルを読んでいる間は、呼ぶたびに長さが変わりうる。文字列と一緒に返った長さを使う。メインスレッドで呼ぶ。窓がなくても、音が動いていなくても使える。

| ファイルごとに | 意味 |
| --- | --- |
| `id`・`name` | どの `[[file]]` か。つまり、何に使うか。`name` は CLAP からだけ |
| `source` | `external`：プラグインの中にはない。中にあるものはプラグインと一緒に渡るので、載せない。2 つのプラグインの中身が同じかは、記録（13 章）で分かる |
| `file`・`size`・`sha256` | フォルダを除いた名前、長さ、中身の指紋。後の 2 つは、読んだことがあるときだけ |
| `state` | 上の表のとおり。CLAP からは、`moved` と `unknown` は出ない。開けないファイルも `missing` になり、`unreadable` は製品が鳴らせないファイル（`why` が理由）。ほかに `empty`（選んでいない）と `reading`（あとでもう一度聞く）がある |
| `without` | ないときに製品がすること：`silent`（無音）。代わりの音は鳴らさない |

- ファイルがどこにあったかは、一覧にもメッセージにも出さない。フォルダには、人の名前が入っていることが多い。
- 読むだけ。コピーも、取りに行くことも、送ることもしない。足りないファイルの代わりも入れない。録音を渡してよいかは、持ち主が決める。
- 保存したデータは、だれが作ったものか分からない。だから、ファイルではない場所は読まない。Windows では、別のコンピューターの場所も読まない。そこへサインインしてしまうため。
- VST3 と AU には、ホストに見せる一覧がない。保存したデータは `volund assets` で読める。

## 17. AI とのつなぎ口

### 17.1 AI 用の説明書

`docs/ai.md`（日本語は `docs/ja/ai.md`）。300 行以内、1 ファイルで完結させる。`volund new` が作る `AGENTS.md` から案内する。

自動テスト（`tests/guide.rs` と `tool/tests/guide.rs`）が毎回、次を確かめる。古くなった説明書は、AI にない機能を使わせてしまうため。

- 載せた例を、書いてある手順のとおりに作ると、検査に全部通る。
- 設定の項目、コマンド、検査の番号の一覧が、今の道具と同じ。

説明書は `volund` の中にも入っている。使っている道具と同じバージョンの文を、通信なしで引ける。

| 書き方 | 出すもの |
| --- | --- |
| `volund docs` | 6 冊の章の一覧 |
| `volund docs guide` | 1 冊の全部。`guide` は AI 用の説明書、`parts` は音の部品、`window` は窓の部品、`looks` は look に書ける名前の続き、`blueprint` は設計図の書き方、`spec` はこの仕様書 |
| `volund docs spec 5.5` | その章だけ。`5` と書けば、5.1 から後ろも一緒に出す |
| `volund docs hold` | その言葉がある所 |
| `volund docs spec tail` | その 1 冊の中だけで探す |

- 言葉で探すと、章ごとに、その言葉がある表の行・箇条書き・段落・例だけを出す。先に出すのは、設定の項目や検査の番号の説明、次が見出し、最後が文の中。8 つの章まで出し、残りは数と、絞り方を言う。
- 言葉をいくつか書くと、全部がある所だけを出す。英数字は、語の切れ目で比べる（`hold` で `threshold` は出ない）。
- 見つからなければ、終了コード 2 で終わり、近い綴りがあれば教える。
- `--json` の `docs` は、一覧なら `books`（`name`・`title`・`chapters`）、章なら `id`・`title`・`text`、探したときは `count` と `found`（`id`・`title`・`text`）。

### 17.2 volund mcp

- MCP の標準入出力で動く。道具は `check`・`forge`・`temper`・`listen`・`look` の 5 つ。返すものは `--json` と同じ。
- 触れるのは `--root` で渡した製品のフォルダの中だけ。外を指すパスは断る。
- エラーは「種類、もう一度試してよいか、説明」を返す。
- `seal`・`ship`・`check --break`・`temper --record` は出さない。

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

`ship --publish`・`check --break`・基準をゆるめたままの `ship` と、前のバージョンの曲の音を変える `temper --record` は、対話できる端末で決まった文字を打ち込んだときだけ進む。端末でなければ終了コード 5 で止まる。自動ビルドから公開したいときは、そのサービスの承認の仕組みを使い、承認済みの印を環境変数で渡す。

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
| 保存の形式、プリセット、`volund.lock`、曲の記録（`tests/states/`） | 0.1 で作ったものを、ずっと読める | 同じ |
| 番号 | 変わらない | 同じ |
| 録音スイッチの連絡の形 | 足すだけ | 同じ |
| `volund` クレートの API（`glue` と `view` を除く）、JavaScript の API、`volund.toml` | 変わることがある。変更点と直し方を書く | 大きいバージョンを上げるときだけ変える |
| `--json` の項目 | 足すだけ | 同じ |
| それ以外（`src/`、ページとのやり取りの文字） | 約束しない | 約束しない |

## 22. 対応環境

| OS | できたプラグインが動く所 |
| --- | --- |
| Windows | 10 から（x64）、11 から（ARM64） |
| macOS | 11 から。Apple シリコンと Intel の両対応 |
| Linux | glibc 2.17 から（x64・ARM64）。軽い窓は X11。AAX と AU はない |

- 自由な窓（11.4）には、Windows は WebView2、macOS は WKWebView、Linux は GTK 3 と WebKitGTK を使う。
- 作るのに要るのは Rust 1.91 以上だけ。どの OS でも、どの OS 用も作れる（13 章）。
- `volund` は、`cargo install --git https://github.com/kajisho5/volund` で入れる。`volund` 自身を組み立てるこのときだけは、Rust がふつうに使うつなぐ道具（Linux は gcc、macOS は Xcode のコマンドラインツール、Windows は Visual Studio の C++ の部品）が要る。
- AAX は、Windows の ARM では対象外（今の clap-wrapper が作れない）。
- 確かめたのは、Windows・macOS・Linux の、x64 と ARM64 の PC（GitHub のもの）で、その OS 用を作って検査に通すこと。DAW で動かしたのは Linux だけ。ほかの OS 用を作ったのも Linux の PC だけで、Windows の x64 用は Wine、Linux の ARM 用は CPU の真似をする道具（QEMU）の上で検査した。それを本物の Windows と macOS で動かすのは、まだ試していない。

## 23. 上限

| もの | 上限 |
| --- | --- |
| パラメータ | 1,024 個 |
| 本線のほかの出力 | 15 個 |
| 1 つ目のほかのサイドチェーン | 3 個 |
| 保存データ | 64 MB |
| プリセット | 256 KB |
| 記憶 | メモリ 256 MB、SSD 4 GB（全プラグインの合計。今できている範囲は 8.3） |
| 画面からの 1 回の知らせ | 1 MB |
| 画面のファイル全体 | 16 MB |
| 端末への出力 | 60 行 |
| AI からの提案 | 同時に 1 つ、10 分 |

## 24. ほかの言語のためのライブラリ（`volund library`）

`volund::dsp` の音の部品を、VOLUND で作っていないプログラムで使う：ゲーム、アプリ、台本、道具、別の方法で作ったプラグイン。C を呼べる言語なら、何で書いてもよい。どのフォルダでも動き、プロジェクトはいらない。

```bash
volund library                                # この PC 用
volund library --target windows macos linux   # all でもよい
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/library-ja-dark.svg">
  <img src="../images/figures/library-ja-light.svg" width="760" alt="音の部品のコードは 1 つだけ。Rust の製品からも、読み込むライブラリからも、組み込むライブラリからも、1 ビットも違わない音が出る。組み込むほうの中の名前は全部 volund_ で始まるので、プログラムの sin はそのまま">
</picture>

| `build/library/` の中 | 中身 |
| --- | --- |
| `volund.h` | C と C++ のヘッダー。関数ごとの働き、範囲、単位が書いてある |
| `linux/libvolund.so`, `macos/libvolund.dylib`, `windows/volund.dll` | プログラムを動かすときに読み込むライブラリ |
| `windows/volund.dll.lib` | つなぐ道具が、DLL の代わりに使うもの |
| `linux/libvolund.a`, `macos/libvolund.a`, `windows/volund.lib` | プログラムに組み込むライブラリ |

ARM 用のフォルダは `linux-arm` と `windows-arm`。macOS 用のファイルには、2 種類の CPU の分が入っている。

```c
#include "volund.h"

static volund_ladder *cut;

/* Once, before the sound starts. volund_free(cut) gives the memory back */
void prepare(double rate) {
    const volund_setup setup = {rate, 2, false, false}; /* rate, channels, offline, live */
    cut = volund_ladder_new(&setup);
    volund_ladder_set(cut, 1800.0f, 0.3f);
}
/* Again and again, on the audio thread */
void process(const float *const *in, float *const *out, uint32_t frames) {
    volund_ladder_run(cut, in, out, frames);
}
```

- C++・Python・Swift のプログラムの全文は [examples/library](../../examples/library) にある。どれも同じファイルを書く。
- **音は、Rust の製品と 1 ビットも違わない。** どの言語でも、どの OS と CPU でも、どう区切って呼んでも同じ。曲と一緒に動く部品には、次のサンプルが曲のどこかを `volund_at()` で伝える。
- `_new` がメモリを取り、`volund_free()` が返す。ほかの関数はメモリを取らず、待たないので、全部を音声スレッドで呼べる。1 つの部品を同時に使えるのは、1 つのスレッドだけ。
- `in` と `out` は、チャンネルごとに 1 つのポインターを指す。同じでもよい。NULL の所は無音とみなすか、何も書かない。
- おかしな値は、穏やかに受け止める。範囲の外の値は範囲の中に直し、有限でない数は 0 とみなす。あり得ない条件か、メモリが足りないときは、`_new` が NULL を返す。NULL の部品は何もしない。VOLUND の中で思わぬ失敗が起きたら、関数は戻り、プログラムは続く。
- 静的なライブラリで外から見える名前は、全部 `volund_` で始まる。計算の関数（設計書 7.5）も、一緒に入る Rust の標準ライブラリも同じ。だから、プログラムの `sin` はそのままで、Rust で書いた別のライブラリも一緒に入れられる。ほかの名前が残っていれば、`volund library` は止まる。
- 静的なライブラリは、`build/library/macos/libvolund.a` のように、ファイルの場所でリンカーに渡す。`-lvolund` と書くと、macOS と Linux は、同じフォルダにある、読み込むほうを選ぶ。
- 静的なライブラリを使う Windows のプログラムには、Windows SDK の `ntdll.lib` と `synchronization.lib` も要る。macOS と Linux では、ほかに何もいらない。
- ライブラリに入っていないもの：`Voices`（Rust で書いた声を持つため）、窓、記憶、`Job`。`volund_convolution` は、作ったときの音のまま変わらない。替えるときは、別のスレッドで新しく作る。
- 上のプログラムを、Linux の GCC と Clang で確かめた。静的なライブラリは、Windows 用のプログラムに入れて Wine でも確かめた。自動の試験が、GitHub の Windows・macOS・Linux の PC で同じことをする。

## 25. DAW なしで動くプログラム（`forge --format app`）

製品は、ふつうに開いて使うプログラムにもなる。マイクやギターにかけるエフェクトや、鍵盤で弾く楽器として使える。窓はプラグインと同じ。中のコードも同じなので、音は 1 ビットも違わない。

```bash
volund forge --format app                              # この PC 用
volund forge --format app --target windows macos linux # または全部
```

先に、`formats.build` に `"app"` を足す。つまみ 4 つの製品で 1,326 KB（Linux、x64）。プラグインは 1,293 KB。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/alone-ja-dark.svg">
  <img src="../images/figures/alone-ja-light.svg" width="760" alt="製品は、DAW の中でも、1 つのプログラムとしても、同じ窓で、同じ音を出す。プログラムは、音の機器と鍵盤を自分で開き、設定を自分のファイルに残す">
</picture>

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| できる物 | `build/app/Name.exe` | `build/app/Name.app` | `build/app/Name` |
| 音 | WASAPI（ほかのプログラムと一緒に使う） | CoreAudio | ALSA。PipeWire・PulseAudio・JACK も、これを通して使う |
| MIDI | winmm | CoreMIDI | ALSA |
| 設定を残すフォルダ | `%APPDATA%\<メーカー>\<製品>` | `~/Library/Application Support/<メーカー>/<製品>` | `$XDG_CONFIG_HOME`、なければ `~/.config` の中の `<メーカー>/<製品>` |

はじめは、システムのふつうの出力、入力なし、すべての MIDI 機器で動く。入力は、選ぶまで切っておく。マイクがスピーカーの近くにあると、ハウリングするため。

機器は、窓の下の段で選ぶ。この段があるのは、プログラムだけ：

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/foot-ja-dark.svg">
  <img src="../images/figures/foot-ja-light.svg" width="760" alt="窓の下の段で、何をすると何が起きるか。列を押すと、つまみの場所に、その列の一覧が開く。選ぶと、その機器で鳴る。Escape か、ほかの所を押すと、何も変えずに閉じる">
</picture>

| 列 | 出すものと、選べるもの |
| --- | --- |
| Output | 音の出口：`Default`（システムの設定に付いていく）か、機器 |
| Input | 音の入口：`None` か、機器。楽器にはない |
| MIDI | `All`・`None`・機器 1 つ。音符を受け取る製品だけ |
| Rate | 1 秒のサンプル数：`Default` か、44.1〜192 kHz のどれか |
| Delay | 音が出力の機器の中で待つ時間。読むだけ |

- 選ぶとすぐその機器で鳴り、次に開いたときも残っている。機器が開けないとき、そのレートで動かないときは、前のままにする。できなかったものの名前と理由を、列に 4 秒のあいだ出す。
- 選んだ機器が抜けているときは、警告の色で名前を出し、その上に「Not plugged in」と出す。段の中で、この色を使うのはここだけ。
- キーだけでも使える。Tab で、つまみの次に列へ進む。Enter で一覧を開き、矢印と Enter で選び、Escape で閉じる。画面読み上げソフトからも使える（11.7）。
- 窓の幅が狭く、列が横に並びきらないときは、Rate と Delay を 2 行目に置く。段も窓の一部で、窓と一緒に大きくなり、小さくなる。

同じことは、コマンドの指定でもできる。一度に計算する長さは、指定でだけ選べる：

| 指定 | 選ぶもの |
| --- | --- |
| `--output NAME` | 音の出口：`auto` か、機器 |
| `--input NAME` | 音の入口：`none` か、機器 |
| `--midi NAME` | `all`・`none`・機器 1 つ。音符を受け取る製品だけ |
| `--rate HZ` | 1 秒のサンプル数。8000〜768000 か、`auto`（機器に設定された値） |
| `--frames COUNT` | 一度に計算するサンプル数。16〜8192 か、`auto`（256）。機器が受け付ける長さは限られることがある。実際の長さは、プログラムが知らせる |
| `--list` | 機器の一覧を出して終わる |
| `--help`・`--version` | |

- 機器は、ID、名前、またはほかの機器にない名前の一部で指定する。選んだものは、次に開いたときも残っている。できない指定なら、理由を出して、終了コード 2 で終わる。
- つまみ、窓の大きさなど、DAW ならプロジェクトに保存するもの（9 章）は、変えてから 2 秒後と、終わるときに残す。Ctrl+C で止めると、最後の 2 秒の変更が失われることがある。
- 機器が抜かれたら、ふつうの出力で、入力なしで続ける。選んだ機器が戻れば、そちらに戻る。抜かれたのが入力だけなら、出力はそのまま。使う人がシステムで別の出力に切り替えたら、付いていく。確かめるのは 2 秒ごと。
- 入力と出力が別の機器だと、時計も 2 つになり、進み方が完全には合わない。そこで、あいだに小さな予備を持つ。入力 1 区間分と 2 ms。多くても 1 秒に 1 回、いくつかのサンプルを抜くか、2 度鳴らす。つなぎ目は 128 サンプルかけて混ぜる。それ以外の所では、音は変わらずに通る。Linux と macOS で、同じ機器を入力と出力に使うときは、どれも要らない。Windows では、入力はいつもこの道を通る。
- 音符は 1 区間遅れて鳴る。遅れはいつも同じなので、リズムは揺れない。別の MIDI 機器を選ぶか、機器が抜かれると、押さえていた音符は止まる。
- 曲はない。テンポに合わせるエフェクトには 120 bpm を渡し、再生は止まっている扱いにする。
- 1 チャンネルの機器からの音は、左右に同じものを渡す。1 チャンネルの機器には、左右のまん中を出す。3 チャンネル以上の機器では、はじめの 2 つを使う。
- macOS では、はじめて入力を使うときに、システムが許可を求める。Windows の端末は、窓のあるプログラムを待たない。だから `--list` の答えは、次の入力待ちの後に出る。
- `--no-window`（13 章）を付けると、窓なしで、止めるまで動く。画面のない小さなコンピューターに向く。
- `temper` が調べるのはプラグインのほう。音のコードは同じ。自動の試験では、Linux のドライバーを通して、プログラムとプラグインに同じ音を鳴らさせ、1 ビットも違わないことを確かめる。
- まだないもの：ASIO、機器の独占、3 チャンネル以上、まとまり。まとまりでは、`app` は飛ばす。
- 確かめたこと：Linux の ALSA。Windows 用のプログラムを Wine で。どちらも、マウスでもキーでも。Windows と macOS そのものでは、GitHub の PC で、機器の一覧を出す、窓を開く、閉じると終わる、の所まで。Windows では、キーが中の窓に届くことも。耳で聴いた人はまだいない。

## 26. 自分のプログラムの窓に部品を出す（`volund::surface`）

Rust のプログラムは、自分の窓に VOLUND の部品を出せる。ページなら、ブラウザに出せる。プラグインではないので、`volund.toml` も、つまみの番号も、DAW もない。流れは、設計書 11.3 の図にある。

```toml
[dependencies]
volund = { path = "path/to/volund", default-features = false }   # VOLUND のフォルダ
```

```rust
use volund::draw::*;
use volund::surface::{DARK, LIGHT, Surface};

let mut level = Surface::new(Level::new("Threshold"), LIGHT, 1.0); // Level は自作の部品（docs/ja/window.md）

level.touch(touch);                          // 何かが起きた
let moves = level.step(seconds);             // true：次のコマで、もう 1 度
if let Some(area) = level.paint(&mut pixels) {
    show(&pixels, area);                     // 変わったのは、ここだけ
}
```

| 呼ぶもの | すること |
| --- | --- |
| `Surface::new(part, theme, zoom)` | 部品 1 つと、その絵。`theme` は `LIGHT` か `DARK`。`zoom` は 100 % で 1、0.25〜8。外れた値は、範囲の中に入れる |
| `size()` | 幅と高さ（画素）。`paint()` の前に毎回聞く。部品はいつでも大きさを変えられ、絵もそれに合わせる |
| `look(theme, zoom)` | 色か大きさを変える。次に全部を塗る |
| `piece()`、`change(work)` | 部品を読む。外から変える |
| `touch(touch)` | マウス・指・ホイール。100 % での画素で渡す（窓での場所を、拡大率で割る）。押し始めた場所の `from` は、ここで埋める |
| `key(key, fine)` | 部品がキーを使ったら true。使わなければ、プログラムのもの |
| `leave()` | 窓からフォーカスが外れた、またはシステムが操作を取り上げた。押している操作を終え、その続きが来ても無視する |
| `grabs(at)` | ここを押したら部品のものか。違うなら、指で後ろをスクロールしてよい |
| `turn_off(true)` | 薄く描き、マウスもキーも受け付けない |
| `hear(sound)` | 音を見せる部品に、音を渡す |
| `step(seconds)` | 時間を進める。false なら、何かが起きるまで何もしなくてよい |
| `paint(pixels)` | 変わった所を塗り、それがどこかを返す。`None` は、何も変わっていない。`pixels` は絵の全体で、上の行から順に並ぶ。次に呼ぶまで、そのまま持っておく。1 つは `0xffBBGGRR` で、メモリでは赤・緑・青・255 の順。canvas にそのまま渡せる。足りないと panic する |
| `add_typeface(file)` | VOLUND が持たない文字のための、TrueType か OpenType のファイルの中身（`.ttf`・`.otf`・`.ttc`）。パソコンの書体（11.6）より先に使い、いくつもあれば新しいものから使う。最初の絵の前に呼ぶか、後で `look()` を呼ぶ。false なら使えない。途中で切れているか、読めない種類のもの。プログラムが終わるまで、メモリに残る |

- **`default-features = false` と書く。** `plugin` という機能、つまり音・形式・窓を外す。書かないと、VOLUND の `sin`・`pow` などの計算の関数（設計書の D16）が、プログラム全体で OS のものに置き換わり、プログラム自身の計算の最後の桁が変わりうる。プラグインでは、それが、どこでも同じ音になる理由。
- 21 章の約束は、`volund::surface` と `volund::draw` にだけ当てはまる。`volund::view` は隠してあり、いつでも変わりうる。
- つまみの番号と結び付く `Knob` は、製品だけのもの。ここでは、部品が自分で値を持つ。
- `Surface` 1 つが部品 1 つ。部品がいくつもある窓は、`Surface` をいくつも持ち、置く場所はプログラムが決める。
- 部品の panic は、ここでは止めない。製品の中では止める（11.2）。DAW を巻き込むため。
- 同じ呼び方をすれば、どの画素も同じ絵になる。

**ブラウザで。** `rustup target add wasm32-unknown-unknown` のあと、`cargo build --release --lib --target wasm32-unknown-unknown` で作れる。ほかの道具は要らない。VOLUND のほかの部分はブラウザ用に作れないので、`default-features = false` が要る。ブラウザで絵が正しくても、音については何も言えない。

- できたファイルは、ページに何も求めない。ページは、自分で書いた関数を呼び、画素を canvas に写す。
- パソコンの書体は使えない。VOLUND にも、`add_typeface()` の書体にもない文字は □ になる。WOFF と WOFF2 は読めない。
- panic すると、ページのプログラムが止まる。

[examples/surface](../../examples/surface) に、見本が丸ごとある。1 つの部品を、絵をファイルに書くプログラムとしても、ページとしても動かす。ページのファイルは、ヨーロッパの文字を含めて 264 KB。

- 確かめたこと：Linux での自動の試験が、両方をリポジトリの外で作り、8 枚の絵を比べる。押して引いたとき、フォーカスが外れたとき、暗い色、200 %、別の大きさ、日本語の文字など。値は 1 つも違わない。そこでは、ページを Node で動かす。Windows と macOS では、プログラムだけを動かす。Linux の Chromium では、手でも試した。マウス、両方の色、書体の読み込み。ほかのブラウザとスマートフォンは、試していない。
- まだないもの：変換して打つ文字、マウスの中・右のボタン、画面の読み上げに要る情報。
