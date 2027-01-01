# 自分のホストで使う

[English](README.md)

VOLUND の製品を、DAW も窓も音の機器もなしで鳴らし、音をビット単位で照合する小さな Rust のプログラム。使うのは CLAP だけで、ほかのクレートも VOLUND も使わない。動く見本として読んでも、自分のホストに一部を取り込んでもよい。

## 試す

`volund repeat --record` は、製品の音を、その音を作った状態・つまみの動き・音符と一緒にフォルダへ残す。このホストは、そのフォルダを鳴らして比べる。

```bash
volund repeat take --record --input a.wav --set gain=-6     # 製品のフォルダで、volund forge のあと
rustc --edition 2024 -O examples/host/main.rs -o host       # VOLUND のフォルダで
./host "path/to/Plain Gain.clap" path/to/take
```

```text
com.example.plain-gain: [2] channels in, [2] out, latency 0, tail 0
as it was kept: same
again, in blocks of 1024: same
saved, loaded into a new one, with a pause, in blocks of 37 and 256: same
memory asked for while playing: 0 times
```

終了コードは、全部同じなら 0、違いがあれば 1、鳴らせなければ 2。

## 呼ぶ順番

| 段階 | ホストが呼ぶもの | スレッド |
| --- | --- | --- |
| ファイルを開く | `clap_entry` を探し、`init(path)` を 1 回、`get_factory()`、id を渡して `create_plugin()`、プラグインの `init()` | メイン |
| ポートを見る | `clap.audio-ports`：入力と出力のチャンネル数。楽器に入力はない。2 つめの入力はサイドチェイン | メイン |
| 音を復元する | `clap.state`：`load()`。始める前に呼ぶ。そうすれば、前の設定で鳴るブロックがない | メイン |
| サイドチェインに何もつながない | `clap.audio-ports-activation`：始める前に `set_active(input, 1, false)`。無音を渡すのとは違う。無音だと、コンプレッサーはそれを聴いてしまう | メイン |
| 始める | ファイルへ書き出すなら `clap.render`：`set(offline)`。それから `activate(サンプルレート, 1, いちばん長いブロック)`。`clap.latency` と `clap.tail` はここで聞ける | メイン |
| | `start_processing()` | 音声 |
| ブロックごと | `process()` に、音、時刻順のイベント、曲の中の位置を渡す | 音声 |
| ブロックの間 | プラグインが頼んでいたら `on_main_thread()`。再起動を頼んでいたら、止めて始め直す | メイン |
| 最初からもう一度 | `reset()` で、残っている響きを消す。つまみは動いたままなので、状態も読み直す | 音声 |
| 一時停止 | `stop_processing()`、あとで `start_processing()`。鳴っていた響きは続きから鳴る | 音声 |
| 終わり | `stop_processing()` | 音声 |
| | `deactivate()`、`destroy()`。そのファイルのプラグインがなくなったら、ファイルの `deinit()` | メイン |

このプログラムは、全部を 1 つのスレッドで順に呼ぶ。書き出しなら、それでよい。音の機器につなぐときは、「音声」の呼び出しは機器のスレッドで行う。そのスレッドでは、メモリの確保、ロック待ち、ファイル操作をしない。`Player::block()` はこれを守っている。必要なものは先に作ってあり、本当に確保していないかをプログラムが数えている。

- **レイテンシー。** 出てくる音は、そのサンプル数だけ遅れる。先頭から取り除くか、ほかのトラックを遅らせる。
- **余韻。** 入力が終わったあと、その長さだけ無音を渡し続ける。`u32::MAX` は、終わらないという意味。
- **イベント。** 時刻は、ブロックの先頭から数える。同じ時刻なら、鍵を押す前につまみを動かす。つまみは次の格子から効く。格子はブロックではなく音の先頭から数えるので、ブロックの長さを変えても音は変わらない。

## 一致しないとき

- 別の音になっている。プラグインの隣の記録（`Plain Gain.clap.json`）の `engine` を、`repeat.toml` のものと比べる。
- サンプルレートかつまみの値が違う。または、片方だけサイドチェインがつながっている。
- 書き出しだと知らせていない。裏で計算する製品は、そのとき遅れてもよいことになっている。
- 製品が、保存もされず `reset()` でも消えないものを持っている。`volund repeat` はこれを調べる。

## 当てにしてよいもの

ほかのホストに VOLUND が約束するのは、CLAP である。ツールの中のホスト（`tool/host/`）は検査用で、予告なく変わる。次の 3 つはおまけで、使わなくてもホストは動く：音の記録（`docs/ja/spec.md` の 13 章）、途中から始めること（8.4）、再生キャッシュを止めること（13 章）。

この見本にないもの：MIDI と指ごとの動き、プラグインが送る音符、プラグインの窓、2 つ以上のプラグイン。
