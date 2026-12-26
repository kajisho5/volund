# 設計図の書き方

設計図は、作るものを、作る前に決めておくもの。この本は、VOLUND で作る製品の設計図を、1 人で、または AI と一緒に書くときの、基本をまとめたもの。VOLUND 自身の設計も、同じ書き方で書いてある。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/blueprint-ja-dark.svg">
  <img src="../images/figures/blueprint-ja-light.svg" width="760" alt="考えが 1 つの表になり、コード・図・試験が、同じ表を読む。不具合が見つかったら、表に戻って、無かったマスを足す">
</picture>

## 1. 何の役に立つか

- 設計図の 1 行は、すぐに直せる。間違った決めごとの上に書いたコードは、そうはいかない。
- 人と AI が、同じ決めごとを読む。だから、どちらも推測しなくてよい。
- 不具合の多くは、だれも考えていなかった場面で起きる。設計図は、その全部を見ることになる。

## 2. 何を書くか

製品のフォルダに、`DESIGN.md` として置く。例は、ボタンを押しているあいだ、音をためて鳴らし続ける製品。

| 項目 | 書くこと | 例 |
| --- | --- | --- |
| だれのための、どんなものか | 1〜2 文 | ボタンが入っているあいだ、直前の 1 秒の音を鳴らし続ける。その上に重ねて弾くため |
| できあがりの条件 | 確かめられること。数があるものは、数で | `volund temper` に合格する。始まりと終わりに、プチッという音が聞こえない |
| やらないこと | 期待されそうだが、作らないもの | ためた音に、さらに重ねて録ること |
| 音の通り道 | 入口から出口までの図 | 入口、記憶、なめらかに切り替える所、出口 |
| 様子が変わるもの | 全部のマスがある表（4 章） | ボタン |
| 数 | 範囲、単位、はじめの値と、その出どころ | 長さ：0.1〜4 秒、はじめは 1 秒。耳で決めた |
| うまくいかない場面 | そのとき、何が聞こえ、何が見えるか | 再生が止まる、サンプルレートが変わる、ボタンを 2 回押す |
| まだ分からないこと | 問いと、答えの出し方（7 章） | 切り替えにかける長さ：5・10・20 ms を試す |

## 3. 書く順番

1. どんなものか、だれのためか、できあがりの条件を書く。確かめ方を言えないなら、まだ決まっていない。
2. やらないことを書く。
3. 音の通り道を、図にする。
4. 様子が変わるものを全部見つけ、1 つずつ表にする。
5. 数と、その出どころを書く。
6. その製品を初めて知る人のつもりで読む。推測しないと読めない所は、決めごとが抜けている。
7. それからコードを書く。コードと設計図が食い違ったら、手を止めて、先に設計図を直す。

## 4. 様子の表

1 つずつ、こう考える：同じことが 2 回起きたら、2 回目は違う動きをするか。するなら、様子を持っている。入っているボタン、ためている途中の記憶、押さえている音符は、どれもそう。

次に、起こりうる出来事を並べる。探す場所は 5 つ：

- 人：押す、離す、回す、打つ、窓を閉じる
- DAW：再生が始まる、止まる、飛ぶ、サンプルレートが変わる、保存したものが読み込まれる
- 時間：いっぱいになる、消え終わる、待ち時間が過ぎる
- 製品のほかの部分：一覧が開く、別のボタンが押される
- 外：機器が抜かれる、キーボードのキーがほかの窓へ移る

横に様子、縦に出来事を並べ、全部のマスを決める。何も起こらないマスも多い。それも書く。空いたマスを見ても、だれかが考えたのかどうか、分からないから。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/figures/freeze-ja-dark.svg">
  <img src="../images/figures/freeze-ja-light.svg" width="760" alt="音をためるボタンの、全部のマス。横は 3 つの様子：切れている、ためている、いっぱい。縦は 4 つの出来事：押す、いっぱいになる、再生が止まる、離す。いっぱいのときに再生が止まると、またためるところから始まる">
</picture>

いっぱいのときに、再生が止まるマスを見る。このとき VOLUND は `reset()` を呼び、記憶は空になる。このマスを決めていなかったら、ボタンは音をためていると言っているのに、何も聞こえない。

## 5. コードの中の表

表は 1 回だけ、関数として書く。コードがそれを引くので、コードと設計図はずれない。残りをまとめる `_` は書かない。書かなければ、様子や出来事を足したとき、全部のマスを決めるまで組み立てが通らない。

```rust
/// What the button that holds the sound is doing
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hold {
    Off,
    Filling,
    Full,
}
/// What can happen
#[derive(Clone, Copy, PartialEq, Debug)]
enum Turn {
    Press,
    Filled,
    Stop,
    Release,
}

/// Every cell. Add a state or an event, and it does not build until all of its cells are decided
const fn next(hold: Hold, turn: Turn) -> Hold {
    match (turn, hold) {
        (Turn::Press, Hold::Off) => Hold::Filling,
        (Turn::Filled, Hold::Filling) => Hold::Full,
        // After a stop the memory is empty. The button is still on, so it listens again
        (Turn::Stop, Hold::Filling | Hold::Full) => Hold::Filling,
        (Turn::Release, Hold::Off | Hold::Filling | Hold::Full) => Hold::Off,
        (Turn::Press, Hold::Filling | Hold::Full) | (Turn::Filled, Hold::Off | Hold::Full) | (Turn::Stop, Hold::Off) => hold,
    }
}
```

## 6. 全部をたどる試験

様子の数は限られているので、試験はその全部をたどれる。いつも正しいはずのことを書き、どの様子でも、どの出来事も、試験に通らせる。1 度 `volund forge` したあとは、`cargo test` で動く。

```rust
/// Visits every situation there can be, however long the way. If one is wrong, the way to it is shown
#[test]
fn what_is_held_is_really_there() {
    let mut all = vec![(Hold::Off, false, Vec::new())]; // the state, whether the memory is full, and the way there
    let mut n = 0;
    while let Some((hold, is_full, way)) = all.get(n).cloned() {
        for turn in [Turn::Press, Turn::Filled, Turn::Stop, Turn::Release] {
            let is_full = match turn {
                Turn::Filled => is_full || hold == Hold::Filling,
                Turn::Stop => false,
                Turn::Press | Turn::Release => is_full,
            };
            let (to, way) = (next(hold, turn), [&way[..], &[turn]].concat());
            assert!(to != Hold::Full || is_full, "it plays a memory that is empty: {way:?}");
            if all.iter().all(|one| (one.0, one.1) != (to, is_full)) {
                all.push((to, is_full, way));
            }
        }
        n += 1;
    }
}
```

そのあと、マスを 1 つわざと壊し、試験が見つけるのを見る。`Turn::Stop` で `Hold::Full` をそのままにすると、この試験は `it plays a memory that is empty: [Press, Filled, Stop]` と言う。1 度も落ちたことのない試験は、落ちることができるかどうか、まだ分からない。

## 7. 知っていることと、知らないこと

- 3 つを分けて書く：確かめたこと、推測していること、分からないこと。
- 数には、単位と出どころを付ける：測った、計算した、耳で決めた。
- 「など」「必要に応じて」「適切に」と書かない。抜けている決めごとを隠してしまう。
- 分からないことには、どうやって、いつまでに答えを出すかを書く。

## 8. 図

- 1 つの図で、1 つのことを見せる。何の図かを言うのに 2 文いるなら、図を 2 つに分ける。
- めったに起きない場面も描く。忘れられるのは、そこだから。
- まわりの文がなくても分かるようにする。同じことを `alt` に言葉で書く。見えない人と、AI のため。
- できれば、図は表からコードで描く。製品なら、Markdown の表で足りる。

## 9. 不具合を見つけたとき

1. マスを探す。どの様子の、どの出来事が、表に無かったのか。または、決め方を間違えたのか。
2. 先に表を直す。様子や出来事を足すと、隣のマスも一緒に付いてくるので、そこも考えることになる。
3. 不具合を見せる試験を書き、落ちるのを見る。
4. コードを直し、試験が通るのを見る。

## 10. コードを書く前に

- できあがったことの確かめ方を言える。
- どの表にも、全部のマスがある。何も起こらないマスも。
- どの数にも単位があり、出どころが書いてある。
- 再生が止まったとき、サンプルレートが変わったとき、保存したものを読み込んだときに、何が聞こえるかが書いてある。
- 分からないことが、問いとして書いてある。
- ほかの人や、設計図だけを見た AI が、これから作るものを説明できる。
