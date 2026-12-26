# @NAME@

VOLUND で作るオーディオプラグイン。音の処理は Rust。
書く前に、次を実行して読む。設定の項目、Rust の API、守ること、例が 1 つにまとまっている。

```bash
volund docs guide --lang ja
```

フィルター・歪み・コンプ・残響などの部品は `volund docs parts --lang ja` にあるので、自分で書く前に探す。ほかは、`volund docs latency --lang ja` のように言葉で引く。

新しいものを作る前や、様子が変わるもの（入ったままのボタン、録音、声など）を足す前に、先に設計図を書く。書き方は `volund docs blueprint --lang ja` にある。

## 直す場所

| ファイル | 中身 |
| --- | --- |
| `volund.toml` | 製品の情報とパラメータ。つまみを足す・変えるのは、ここだけ |
| `src/lib.rs` | 音の処理 |
| `volund.lock` | つまみの番号の記録。最初の `volund check` が作る。人も AI も直さず、`volund.toml` と一緒にコミットする |
| `Cargo.toml` | Rust のプロジェクトの設定。ふだんは直さない。`Cargo.lock` は cargo が作るので、一緒にコミットする |
| `tests/states/` | 公開したバージョンの曲と、その音の記録。`volund temper --record` が書く。人も AI も直さず、コミットする |
| `build/` | できたもの。コミットしない |

## 進め方

1. 直したら、`volund check`（設定と番号）、`volund forge`（ビルド）、`volund temper --quick`（検査）の順に通す。
2. 出た問題には、場所・原因・直し方が付く。番号の意味は `volund explain C03`。どのコマンドも、`--lang ja` で日本語に、`--json` で機械が読む形になる。
3. 通らない検査は、ごまかさずに人へ伝える。
4. 公開するときは、全部の検査（`volund temper`）のあとで `volund temper --record` を実行し、今のバージョンの曲と音を残す。次からは、直したときに前の曲の音が変わると、検査 S14 で止まる。

## 音の処理の決まり

- 係数の計算は `control()`（32 サンプルごと）、音の計算は `process()`、音の記憶を消すのは `reset()`。
- この 3 つは音声スレッドで動く。メモリの確保、ロック、ファイル、文字の出力をしない。
- 長さがレートで変わる置き場は、`prepare()` の中で `setup.buffer::<f32>(n)` から受け取る。`Vec` や `Box` は使わない。
- つまみは `p.<id>` で読む（id の `.` は `_`）。`.at(i)` は i 番目の値、`.gain(i)` は dB をゲインに直した値、`.now()` は格子の頭の値、段階は `p.shape == Shape::Hard`。
- 遅延を足すなら `latency()`、音が残るなら `tail()` で、本当の長さを返す。
- Mix・Output・Bypass は共通の枠が受け持つ。自分では書かない。
- `unsafe` は使わない（`#![forbid(unsafe_code)]` を外さない）。

## 人がすること

- `volund.lock` をコミットしたあとで、パラメータの範囲・曲線・段階の順番を変える（`volund check --break`）。新しい id で足すだけなら、人はいらない。
- 前のバージョンの曲の音を、わざと変える（`volund.toml` の `version` を上げて、`volund temper --record`）。
- 検査の基準をゆるめる（`volund.toml` の `[[temper.allow]]`）。
- 署名と公開。

鍵、証明書、AAX の SDK は、このフォルダに入れない。
