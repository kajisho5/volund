# third_party

VOLUND は、ほかの人のライブラリを使っていない。ただし、DAW とつなぐ口の定義（構造体の並びと番号）は、下の公式のヘッダーを Rust に写した。そのライセンスを、ここに置いている。

| 写した元 | 使ったもの | バージョン | 写した先 | ライセンス |
| --- | --- | --- | --- | --- |
| [CLAP](https://github.com/free-audio/clap) | `include/clap` のうち、使う部分 | 1.2.10（195b42a） | `src/formats/clap/abi.rs` | MIT（`clap/LICENSE`） |
| [clap-wrapper](https://github.com/free-audio/clap-wrapper) | AU の番号を渡す構造体 1 つ | 0.16.0（1cca996） | `src/formats/clap/abi.rs` | MIT（`clap-wrapper/LICENSE`） |
| [VST 3 SDK](https://github.com/steinbergmedia/vst3_pluginterfaces) | `pluginterfaces` のうち、使う部分 | 3.8.0 build 66（31d6eeb） | `src/formats/vst3/abi.rs` | MIT（`vst3/LICENSE.txt`） |

写し間違いがないかは、`cargo test` が見る。公式のヘッダーを C++ のコンパイラに通して、大きさ（`sizeof`）と並び（`offsetof`）を出し、その数と比べている。
