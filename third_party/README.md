# third_party

VOLUND は、ほかの人のライブラリを使っていない。ただし、DAW とつなぐ口の定義（構造体の並びと番号）は、下の公式のヘッダーを Rust に写した。そのライセンスを、ここに置いている。

| 写した元 | 使ったもの | バージョン | 写した先 | ライセンス |
| --- | --- | --- | --- | --- |
| [CLAP](https://github.com/free-audio/clap) | `include/clap` のうち、使う部分 | 1.2.10（195b42a） | `src/formats/clap/abi.rs` | MIT（`clap/LICENSE`） |
| [VST 3 SDK](https://github.com/steinbergmedia/vst3_pluginterfaces) | `pluginterfaces` のうち、使う部分 | 3.8.0 build 66（31d6eeb） | `src/formats/vst3/abi.rs` | MIT（`vst3/LICENSE.txt`） |

画面の文字は、[Geist](https://github.com/vercel/geist-font)（SIL Open Font License 1.1、`geist/OFL.txt`）の形を使う。`src/view/geist.bin` は、公開されている Geist（可変書体、npm の `@fontsource-variable/geist` 5.3.1）から、英数字と記号 106 字の輪郭と、字の間の詰め方を抜き出して、小さく詰め直したもの。太さ 450 の形と、650 までの差を持つ。形は変えていない。著作権の表示も入れてあるので、できたプラグインの中にも残る。

写し間違いがないかは、`cargo test` が見る。公式のヘッダーを C++ のコンパイラに通して、大きさ（`sizeof`）と並び（`offsetof`）を出し、その数と比べている。

AU の口の定義（`src/formats/au/abi.rs`）は、写したものではない。番号と並びを、Apple の AudioUnitSDK（Apache License 2.0）と、公開されている Rust の定義（objc2-audio-toolbox）で確かめて、自分で書いた。Apple の開発キットのファイルは使っていない。
