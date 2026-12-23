# AGENTS.md — VOLUND

オーディオプラグイン用のフレームワーク。C++17、道具は Python 3.11 以上（標準ライブラリだけ）。

## 正

| 何 | どこ |
| --- | --- |
| 目的、決定と理由、作る順番、終わりの条件 | `docs/design.md` |
| 動き、形式、API、検査項目、上限 | `docs/spec.md` |

- 食い違ったら、実装を止めて文書を先に直す。動きを変えたら、同じコミットで `docs/spec.md` も直す。
- 前の段階が「終わりの条件」を満たすまで、次の段階のものを作らない。
- 速さに関わる変更は、前と後を同じ条件で測る。既存のフレームワークに負けたら、直すか、理由を報告する（設計書の G14）。

## 決まり

- 日本語で簡潔に書く。「版」ではなく「バージョン」と書く。
- 事実・推測・未確認を分けて書く。測っていない数値を、測ったように書かない。
- 検査の基準をゆるめて通さない。ゆるめるときは理由を残し、人に知らせる。
- 頼まれていない機能、ついでの整理、依存のバージョン上げをしない。
- 音声スレッドで、メモリの確保・ロック・ファイル操作をしない。

## フォルダ

| 場所 | 中身 |
| --- | --- |
| `include/volund/` | 製品が使う C++ の API。互換を約束するのは、ここと道具の使い方だけ |
| `src/runtime/`・`src/formats/` | 音の土台（格子、つまみ、共通の枠、記憶、保存）と、CLAP・VST3 の口 |
| `tool/volund/` | `volund` コマンド。ひな形は `template/`、検査番号の説明は `explain.toml` |
| `temper/` | 検査で使うホスト（C++） |
| `docs/ai.md` | 製品を作る AI 用の説明書。項目・コマンド・検査を変えたら直す（`tests/guide` が食い違いを見つける） |

## 確かめ方

変えた所に合わせて流す。push の前には全部流す。

```bash
cmake -S tests/unit -B build/tests && cmake --build build/tests -j4 && build/tests/volund-unit   # 音の土台
python3 -m unittest discover -s tests/tool     # 設定、番号、コマンド
python3 -m unittest discover -s tests/forge    # ビルド
python3 -m unittest discover -s tests/temper   # 検査：わざと壊した見本が、狙った番号で落ちるか
python3 -m unittest discover -s tests/guide    # 説明書の例と見本が、手順のとおりに作れて、検査に通るか
```

- 音の土台を変えたら、`-DVOLUND_SANITIZE=address` と `=thread` でも単体テストを流す。
- 公式の検査は、`VOLUND_CLAP_VALIDATOR`・`VOLUND_VST3_VALIDATOR` で場所を教えると、一緒に動く。
- 検査を足したら、それで落ちる見本を `tests/temper/products/` に足す。

## 入れてはいけないもの

- AAX の SDK と、そこから写したコード
- 鍵、証明書、トークン、`.env`
- 実在の人・会社の名前を使った見本やテストデータ
- 比較や参考にした、ほかのフレームワークの名前（文書・コード・コミット・PR のどこにも書かない）
