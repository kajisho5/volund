# 窓の部品

プラグインの窓に出る、つまみ・ボタン・メーター・グラフ。1 章は選び方、2 章から後ろは、VOLUND に新しい部品を足すときの作り方。どの部品も Rust の式だけで描き、画像は使わない。

## 1. 選んで使う

`volund.toml` に `look` を 1 行書く。書かなければ、標準の見た目になる。

```toml
[[param]]
id = "drive"
name = "Drive"
min = 0.0
max = 24.0
default = 6.0
unit = "dB"
look = "coil"

[[readout]]
id = "out"
name = "Output"
kind = "output"
look = "tilt"
```

| 書く所 | 選べるもの | 種類の数 |
| --- | --- | --- |
| `[[param]]` | つまみ・切り替え・並べた名前 | 27 |
| `[[readout]]` | メーター・グラフ・立体・水や火や光 | 88 |
| `[[action]]` | ボタン | 13 |

- それぞれの見せ方は、[仕様書](spec.md) 11.1 にある。`[[readout]]` には、ほかに [もっとある窓の部品](looks.md) の名前も書ける。
- 使った部品だけが、できあがったプラグインに入る。
- `volund forge` のあとで `volund look` を動かすと、窓の絵が `build/look/` にできる。
- 合うものがなければ、自分で描く。自分の製品の中に置くなら 1.1、みんなが使えるように VOLUND に足すなら 3 章。

### 1.1 自分の製品の中に、自分の部品

部品を製品の中で描いて、好きな場所に置くこともできる。VOLUND 本体は直さなくてよい。どこに置くかを `volund.toml` に書く：

```toml
[[place]]
own    = "parts::pad"
params = ["tone", "volund.mix"]
at     = [260, 70]
```

`src/lib.rs` に `mod parts;` と書き、`src/parts.rs` にこう書く：

```rust
//! 2 つのつまみを一度に動かすパッド。1 つ目は左右、2 つ目は上下

use volund::draw::*;

const SIDE: f32 = 160.0;

/// `volund.toml` の `own = "parts::pad"` が、この関数を指す。`knobs` は `params` に書いたつまみで、順番も同じ
pub fn pad(knobs: &[Knob]) -> Box<dyn Piece> {
    Box::new(Pad { knobs: [knobs[0], knobs[1]], goal: [0.0; 2], seen: [Spring::new(0.0); 2] })
}

struct Pad {
    knobs: [Knob; 2],
    goal: [f32; 2],    // つまみの位置。0〜1
    seen: [Spring; 2], // 点を描く場所。`goal` を追いかける
}

impl Piece for Pad {
    fn size(&self) -> (f32, f32) {
        (SIDE, SIDE + 24.0)
    }

    fn draw(&self, to: &mut Sheet) {
        let p = at(self.seen[0].at * SIDE, (1.0 - self.seen[1].at) * SIDE);
        to.frame(Area::of(0.0, 0.0, SIDE, SIDE), THIN, HINT);
        to.line(at(p.x, 0.0), at(p.x, SIDE), THIN, FAINT);
        to.line(at(0.0, p.y), at(SIDE, p.y), THIN, FAINT);
        to.dot(p, 6.0, INK);
        to.text(&self.knobs[0].text(self.goal[0]), at(0.0, SIDE + 18.0), UNIT, SOFT, Side::Left);
        to.text(&self.knobs[1].text(self.goal[1]), at(SIDE, SIDE + 18.0), UNIT, SOFT, Side::Right);
    }

    fn step(&mut self, seconds: f32) -> bool {
        let [x, y] = &mut self.seen;
        x.go(self.goal[0], 0.03, 0.001, seconds) | y.go(self.goal[1], 0.03, 0.001, seconds)
    }

    fn touch(&mut self, touch: &Touch) {
        if matches!(touch.phase, Phase::Down | Phase::Move) {
            self.goal = [(touch.at.x / SIDE).clamp(0.0, 1.0), (1.0 - touch.at.y / SIDE).clamp(0.0, 1.0)];
        }
    }

    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.001 } else { 0.01 };
        let (i, by) = match key {
            Key::Right => (0, by),
            Key::Left => (0, -by),
            Key::Up => (1, by),
            Key::Down => (1, -by),
            _ => return false,
        };
        self.goal[i] = (self.goal[i] + by).clamp(0.0, 1.0);
        true
    }

    /// つまみが、DAW・音色・ほかの部品で動いた
    fn set(&mut self, values: &[f32]) {
        self.goal = [values[0], values[1]];
    }

    /// 触る・キーのたびに読まれる。変わったものが DAW へ行く
    fn values(&self) -> &[f32] {
        &self.goal
    }

    fn says(&self) -> String {
        let one = |i: usize| format!("{} {}", self.knobs[i].name(), self.knobs[i].text(self.goal[i]));
        format!("{}, {}", one(0), one(1))
    }
}
```

- `[[place]]` を 1 つ書いたら、窓に出すほかのものにも要る。先に `volund look --places` を流すと、いまの並びのまま全部を書き出す。詳しくは[仕様書](spec.md) 11.2。
- 部品の約束（2 章）と、描く・動かす・触る（4〜6 章）は、VOLUND の中の部品も自分の部品も同じ。要るものは `use volund::draw::*;` でそろう。
- つまみを動かす部品だけの関数が 2 つある。`set(values)` は今の位置を知らせ、`values()` は触るたびに「どこへ動かすか」を聞く。どちらも 0〜1 の数。
- `volund look` で絵にできる。文字は、ほかの部品と同じように `volund temper` が確かめる（U04）。

## 2. 部品の約束

部品は、覚えているものと、それを描く関数でできている。外から届くのは、音と指と時間の 3 つだけ。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/piece-ja-dark.svg">
  <img src="../images/figures/piece-ja-light.svg" width="760" alt="窓に届いた音は hear()、指は touch()、時間は step() を通って、部品が覚えているものを変える。draw() は覚えているものだけから線を並べ、前と違う 16×16 画素の所だけが塗り直される">
</picture>

`Piece`（`src/view/piece.rs`。製品の中では `use volund::draw::*;`）を実装する。要るのは `size` と `draw` だけで、ほかは使うものだけ書く。

| 関数 | いつ呼ばれるか | すること |
| --- | --- | --- |
| `size()` | 並べるとき | 幅と高さを返す |
| `hear(sound)` | 音が届いたとき | 測って、覚える |
| `weigh(change)` | 製品の前と後の音が届いたとき。`kind = "change"` のものだけ | 比べて、覚える |
| `touch(touch)` | 指やマウスが動いたとき | 値を変える |
| `key(key, fine)` | 選ばれている間に、キーが押されたとき | 使ったら `true` |
| `step(seconds)` | 1 コマごと | 動きを進める。まだ動くなら `true` |
| `draw(to)` | 1 コマごと | 今の様子を、線と文字で並べる |
| `set(values)`・`values()` | つまみを動かす部品だけ（1.1） | 今の位置を受け取る。どこへ動かすかを答える |
| `reset()` | 2 回続けて押したときなど | 初めに戻す |
| `twice(at)` | 二度押しのとき。`reset()` より先 | 押した所だけを戻したら `true` を返す。返さなければ、全部が戻る |
| `says()` | 値を言葉で知りたいとき | 今の値を文にする |

守ること：

- `draw()` は、覚えているものだけで決める。時計や乱数を読まない。同じ様子なら、必ず同じ絵になる。
- 何も動いていなければ、`step()` で `false` を返す。返さないと、窓を開いている間ずっと描き続ける。
- どう触ったあとでも、初めに戻れる。
- 赤（`ALARM`）は、人が手を出す必要がある所だけに使う。

## 3. 1 つ作る

例は、低い音と高い音のどちらが大きいかを、てんびんの傾きで見せるメーター `tilt`。本当に VOLUND に入っているもので、下のコードは、そのファイルの全部。

### 3.1 書く

`src/view/kit/more/tilt.rs` を作る。1 つの部品は、試験も入れて 1 つのファイルに書く。

```rust
//! 低い音と高い音のつり合い。作り方の説明（docs/window.md 3 章）は、このファイルをそのまま載せている

use crate::view::gauge::{Gauge, Reads};
use crate::view::kit::Entry;
use crate::view::line::{Point, at};
use crate::view::motion::Spring;
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::sheet::{FAINT, INK, MARKS, SOFT, Sheet, Side};
use std::f32::consts::TAU;

/// 製品の窓で使うための 1 行：名前、何を見せるか、描いてある所の左と右の端、作り方
pub const GAUGE: Gauge = Gauge { name: "tilt", reads: Reads::Sound, area: (16.0, 144.0), make: |_| Box::new(Tilt::default()) };
/// 部品の一覧に載せる 1 行：英語と日本語の、名前と説明
pub const ENTRY: Entry = Entry {
    name: ["Tilt", "つり合い"],
    say: ["The louder half sinks. Hold to freeze", "大きいほうが沈む。押している間は止まる"],
    make: || Box::new(Tilt::default()),
};

/// 覚えておくもの
#[derive(Default)]
struct Tilt {
    low: [f32; 2],   // 左右の音から取り出した、低い音
    power: [f32; 2], // 低い音と高い音の強さ
    lean: Spring,    // 傾き。-1 で左（低い音）、1 で右（高い音）がいちばん沈む
    held: bool,      // 押している間は true
}

impl Piece for Tilt {
    /// 大きさ
    fn size(&self) -> (f32, f32) {
        (160.0, 96.0)
    }

    /// 音が届いた。音のスレッドではないので、ゆっくりでもよい
    fn hear(&mut self, sound: &Sound) {
        if self.held {
            return;
        }
        let part = 1.0 - (-TAU * 640.0 / sound.rate).exp(); // 640 Hz で分ける。20 Hz と 20 kHz の、ちょうどまんなか
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            for (low, x) in self.low.iter_mut().zip([l, r]) {
                *low += part * (x - *low);
                self.power[0] += *low * *low;
                self.power[1] += (x - *low) * (x - *low);
            }
        }
    }

    /// 時間が進んだ。まだ動いているなら true。false を返すと、次に触れるか音が来るまで描かない
    fn step(&mut self, seconds: f32) -> bool {
        if self.held {
            return false;
        }
        let [low, high] = self.power.map(|power| power * (-seconds / 0.3).exp()); // 0.3 秒ほどの平均
        let sounds = low + high > 1.0e-4;
        self.power = if sounds { [low, high] } else { [0.0; 2] };
        let goal = if sounds { ((high / low).log10() * 10.0 / 12.0).clamp(-1.0, 1.0) } else { 0.0 }; // 12 dB の差で、いっぱい
        self.lean.go(goal, 0.09, 0.002, seconds) || sounds
    }

    /// 今の様子を描く。覚えているものだけで決まる
    fn draw(&self, to: &mut Sheet) {
        let end = |side: f32| at(80.0 + 61.0 * side, 40.0 + 22.0 * self.lean.at * side);
        to.line(at(16.0, 40.0), at(144.0, 40.0), 1.2, FAINT); // つり合った所
        to.line(end(-1.0), end(1.0), 6.5, INK);
        to.text("Low", at(16.0, 84.0), MARKS, SOFT, Side::Left);
        to.text("High", at(144.0, 84.0), MARKS, SOFT, Side::Right);
    }

    /// ここを押したら、離すまで自分のものにする
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.held = true,
            Phase::Up | Phase::Leave => self.held = false,
            _ => {}
        }
    }

    /// 初めに戻す。どの部品にも要る
    fn reset(&mut self) {
        *self = Tilt { lean: self.lean, ..Tilt::default() };
    }

    /// 今の値を言葉にする
    fn says(&self) -> String {
        format!("Tilt {:+.1} dB", self.lean.at * 12.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;

    /// 答えの分かっている音で確かめる
    #[test]
    fn the_louder_half_sinks() {
        let hear = |notes: &[f32]| {
            let mut tilt = Tilt::default();
            play(&mut tilt, 2.0, |time| [notes.iter().map(|hertz| (TAU * (hertz * time).fract()).sin() * 0.3).sum(); 2]);
            tilt.lean.at
        };
        assert!(hear(&[100.0]) < -0.95);
        assert!(hear(&[6000.0]) > 0.95);
        assert!(hear(&[100.0, 6000.0]).abs() < 0.05);
    }
}
```

### 3.2 載せる

`src/view/kit/more/list.rs` に、ファイルの名前を 1 行足す。

```rust
more! {
    tilt
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/list-ja-dark.svg">
  <img src="../images/figures/list-ja-light.svg" width="760" alt="list.rs にファイルの名前を 1 つ足すと、4 つの所に入る。volund.toml で選べる look、でたらめに触る試験にも使う部品の一覧、名前の表 docs/looks.md、道具が製品に書き出すファイル">
</picture>

- ファイルには、`GAUGE`（製品の窓で使う 1 行）と `ENTRY`（部品の一覧に載せる 1 行）が要る。
- `GAUGE` の `name` は、ファイルの名前と同じにする。`_` だけは `-` に変える。
- 名前の表は、コードから書き直す：

```bash
VOLUND_LOOKS=write cargo test --lib tests::kit
```

### 3.3 使う

これで、どの製品でも選べる。

```toml
[[readout]]
id = "out"
name = "Balance"
kind = "output"
look = "tilt"
```

### 3.4 確かめる

一覧に載せた部品は、それだけで次の試験に入る。

```bash
cargo test --release --lib -- tests::kit tests::gauge
cargo test --release --lib -- kit::more
cargo test --bin volund
```

- でたらめに触っても、少しずつ塗った絵が、全部を塗り直した絵と 1 画素も違わない。
- どう触ったあとでも、初めの絵に戻る。
- 触らなければ、描くのをやめる。
- 隣の部品にはみ出さない。
- 名前がほかと重ならず、名前の表がコードと同じ。

```bash
VOLUND_LOOK=tilt cargo test --release --lib look_sheets -- --ignored --nocapture
```

これで `target/looks/tilt.png` ができる。左から、無音、小さい音、大きい音、大きい音の中でなぞったところ。上が白い地、下が黒い地。1 コマの時間も出る。名前は `,` でつなげば何個でも書ける。

測り方が正しいかは、部品ごとに、同じファイルの終わりに試験を書く。答えの分かっている音を `play()` で聞かせて、数を比べる。

## 4. 描く

`draw()` に渡る `Sheet` に、下にあるものから順に並べる。長さは、窓を等倍で見たときの画素。大きさの変更と白黒の入れ替えは、`Sheet` がまとめて受け持つ。

| 関数 | 描くもの |
| --- | --- |
| `line`・`path`・`taper` | まっすぐな線、点をつないだ線、太さの変わる線 |
| `ring`・`arc` | 輪と、その一部。角度は 1 周を 1 とする |
| `dot`・`dots` | 丸。たくさんあるなら `dots` |
| `fill`・`band`・`block`・`frame` | 点で囲んだ形、2 本の線の間、四角、四角の枠 |
| `text`・`fitted` | 文字。`fitted` は、幅に入らなければ小さくする |
| `plate` | 画素ごとの濃さを自分で計算する板。立体・水・火・光は、これで描いている |
| `within`・`faded`・`shifted` | 中だけに描く、薄くする、ずらす |

| 濃さ | 使う所 |
| --- | --- |
| `INK` | 主役。今の値 |
| `SOFT` | 単位や、選んでいないもの |
| `FAINT` | 動ける範囲を表す細い線 |
| `HINT` | 目盛り |
| `ALARM` | 人が手を出す必要がある所 |

太い線は 6.5、細い線は 1.2。文字の大きさは `NAME`・`VALUE`・`UNIT`・`MARKS` から選ぶ。

## 5. 動かす

動きも式で書く。1 コマごとの時間が違っても、同じ時刻には同じ所にいる。

| 使うもの | 動き |
| --- | --- |
| `Spring::go(goal, pace, fine, seconds)` | 行き過ぎずに `goal` へ。`pace` は速さ（秒）、`fine` は着いたことにする差 |
| `Spring::swing(goal, hertz, fade, fine, seconds)` | 行き過ぎて、揺れながら `goal` へ |
| `Pose` | 線の両端。先が先に伸びて、後ろが追いつく |
| `span(t, a, b)`・`ease(x)`・`mix(a, b, t)` | `t` が `a` から `b` へ進む間の 0〜1、なめらかな 0〜1、2 つの値の間 |

どちらの `Spring` も、まだ動いていれば `true` を返すので、そのまま `step()` の答えに使える。

## 6. 触る

値を 1 つ動かす部品は、`src/view/kit/mod.rs` の `Grip` に任せる。引く、ホイール、矢印のキー、Shift で細かく、2 回押すと既定、が全部そろう。押して離すと決まる所には `Push` を使う。

| `touch.phase` | いつ |
| --- | --- |
| `Over` | 押さずに上を通っている。マウスだけ |
| `Down` | 押した。`touch.taps` が 2 なら、続けて 2 回目 |
| `Move` | 押したまま動いている |
| `Up` | 離した |
| `Leave` | 上から離れた。押している途中で取り上げられたときも来る |
| `Wheel` | ホイール。量は `touch.turn` |

`Up` が来ないまま `Leave` で終わることがある。押している間だけの様子は、必ず両方で終わらせる。

## 7. 音を読む

`hear()` には、前に届いた分の続きが届く。自分で測るほかに、測ったものを持つ部品が 2 つある。

| 使うもの | 分かること |
| --- | --- |
| `src/view/kit/ear.rs` の `Ear` | 20 Hz〜20 kHz を 96 に分けた大きさ（dB）、左右のどちら寄りか、左右のそろい具合 |
| `src/view/kit/field.rs` の `Field` | `Ear` に加えて、なめらかにした 0〜1 の大きさ、低い音・中・高い音、12 の音の名前、直前の約 5 秒 |

`Field` を使うグラフと立体は、形を決める関数を 1 つ書くだけで作れる。3 章の `GAUGE`・`ENTRY`・`Piece` の代わりに、`show!` の 1 つで済む。

```rust
show! { "pendulums" ["Pendulum wave", "振り子の波"]
    ["One pendulum for each band, low to high. They all meet again every 40 seconds", "音の高さごとに 1 本。左が低い音。ずれては、40 秒ごとに全部がそろう"]
    Hold draw }
```

| 作れるもの | 書くもの | 手本 |
| --- | --- | --- |
| グラフ。押している間は止まる | `Hold` と、`fn(&mut Plate, &Scene)` | `src/view/kit/more/pendulums.rs`・`src/view/kit/graph.rs` |
| 立体。引くと回る | `Turn` と、`fn(&mut Plate, &Scene)` | `src/view/kit/solid.rs` |
| 水や火のように、前の様子から次が決まるもの | `Life` と、`Life` を実装した型 | `src/view/kit/water.rs`・`fire.rs` |

## 8. つまみ・ボタン・名前の線

値を持つ部品は、メーターとは別の所に足す。

| 足すもの | ファイル | 書くもの |
| --- | --- | --- |
| 回す・引くつまみ | `src/view/dial.rs` | `Dial`：描く関数、進める関数、引き方 |
| Off と On の切り替え | `src/view/latch.rs` | `Latch` |
| 並べた名前の下の線の動き | `src/view/gait.rs` | `Gait` |
| ボタン | `src/view/beat.rs` | `Look`：名前、止まるまでの秒数、描く関数 |

どれも、同じファイルの `ALL` に載せると `look` で選べるようになる。仕様書の表は、`every_look` が見る。

## 9. 軽さを測る

```bash
VOLUND_METER=tilt cargo test --release --lib tests::gauge -- --ignored --nocapture
```

1 コマを描く時間が、等倍と 2 倍で出る。重いときは、まず `step()` が止まっているか、次に、変わっていない所まで動かしていないかを見る。塗り直すのは、前と違う 16×16 画素の所だけなので、動く所が狭いほど軽い。
