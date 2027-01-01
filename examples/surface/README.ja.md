# 自分の窓に部品を出す

[English](README.md)

VOLUND が描く部品 1 つを、プラグインも DAW もなしで動かす。Rust のプログラムとしても、ブラウザのページとしても。どちらも同じファイル `src/panel.rs` を使う。呼び方の全部は、[仕様書](../../docs/ja/spec.md)の 26 章にある。

## プログラムとして

```bash
cd examples/surface
cargo run --release -- pictures
```

短い筋書きを順に進め、絵を 1 枚ずつ `pictures/` に書き（PAM 形式）、塗った所を表示する：

```text
0 the first picture: 200 x 48, painted 200 x 48 at 0, 0
1 pressed and dragged: 200 x 48, painted 176 x 48 at 0, 0
2 the window loses the focus: 200 x 48, painted 32 x 32 at 128, 16
3 a key it does not use: 200 x 48, nothing to paint
```

書体のファイルを足すと、VOLUND が持たない文字に使う：`cargo run --release -- pictures some-typeface.ttf`。

窓の仕組みはそれぞれ違うので、ここに窓はない。自分の窓では、次のように呼ぶ：

| 自分の窓で | 呼ぶもの |
| --- | --- |
| マウスを押した、動かした、離した | `touch()`。場所は拡大率で割って渡し、次の絵を頼む |
| キー | `key()`。false なら、そのキーは自分で使ってよい |
| フォーカスが外れた、システムが操作を取り上げた | `leave()` |
| 画面の拡大率や色が変わった | `look()`。そのあと、`size()` の分だけ場所を用意する |
| ほかの所で値が変わった | `change()`。そのあと、次の絵を頼む |
| 絵を出すとき | `step()`、`paint()` の順に呼び、返ってきた所を表示する。次の絵を頼むのは、`step()` が true のときだけ |

## ページとして

```bash
rustup target add wasm32-unknown-unknown
cargo build --release --lib --target wasm32-unknown-unknown
mkdir -p page
cp index.html target/wasm32-unknown-unknown/release/surface.wasm page/
python3 -m http.server --directory page
```

http://localhost:8000 を開く。ブラウザはディスクから直接は読み込まないので、サーバーが要る。部品を引く、システムを暗い色に切り替える、書体を選ぶ、を試せる。

`index.html` が呼ぶ関数は `src/web.rs` にある。間に、パッケージも、作り出されたコードもない。
