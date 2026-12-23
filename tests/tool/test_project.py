"""volund.toml の読み込み（docs/spec.md 3 章）"""

import re
import unittest

from helper import EXAMPLE, JAPANESE, Case, errors
from volund import project, tomlfile
from volund.report import set_language


def param(number: int) -> str:
    return f'\n[[param]]\nid = "p{number}"\nname = "P{number}"\nhelp = "試し"\nmin = 0\nmax = 1\ndefault = 0\n'


DRIVE = EXAMPLE[EXAMPLE.index('[[param]]\nid      = "drive"') : EXAMPLE.index('[[param]]\nid      = "tone"')]
FEATURES = EXAMPLE[EXAMPLE.index("features = ") : EXAMPLE.index("sidechain = ")]

# 名前: (直す前, 直したあと, 番号, 指すはずの行に入っている文字, 知らせの中に出るはずの文字)
MISTAKES = {
    "文字を囲んでいない": ('"First Blade"', "First Blade", "C01", "First Blade", "name     = First Blade"),
    "大文字の NaN": ("min     = 0.0", "min = NaN", "C01", "min = NaN", "数は 0.5"),
    "大文字の True": ("sidechain = false", "sidechain = True", "C01", "sidechain = True", "true と false"),
    "0 を省いた数": ("min     = 0.0", "min = .5", "C01", "min = .5", "数は 0.5"),
    "数に単位": ("default = 6.0", "default = 6dB", "C01", "default = 6dB", "単位"),
    "小数点がカンマ": ("default = 6.0", "default = 6,0", "C01", "default = 6,0", "「,」"),
    "閉じる引用符がない": ('"First Blade"', '"First Blade', "C01", '"First Blade', "閉じる"),
    "同じ項目が 2 回": ('version  = "0.1.0"', 'version = "0.1.0"\nversion = "0.1.1"', "C01", '"0.1.1"', "2 回"),
    "同じ表が 2 回": ("[ui]", '[maker]\nname = "x"\n[ui]', "C01", "[maker]", "2 回"),
    "配列が閉じていない": ('["distortion"]', '["distortion"', "C01", "[maker]", "閉じて"),
    "型違い": ("min     = 0.0", 'min = "0"', "C01", 'min = "0"', "有限の数"),
    "数ではなく真偽": ("min     = 0.0", "min = true", "C01", "min = true", "有限の数"),
    "真偽ではなく数": ("sidechain = false", "sidechain = 0", "C01", "sidechain = 0", "true か false"),
    "nan": ("min     = 0.0", "min = nan", "C01", "min = nan", "有限の数"),
    "無限": ("max     = 24.0", "max = inf", "C01", "max = inf", "有限の数"),
    "大きすぎる整数": ("max     = 24.0", "max = 1" + "0" * 60, "C01", "max = 1000", "3.4e38"),
    "とても大きい既定値": ("default = 6.0", "default = 1" + "0" * 400, "C01", "default = 1000", "有限の数"),
    "桁が多すぎる 16 進": ("default = 6.0", "default = 0x1" + "0" * 5000, "C01", "default = 0x1", "桁の多すぎる整数"),
    "0 になる小ささ": ("min     = 500.0", "min = 1e-300", "C01", "min = 1e-300", "1.2e-38"),
    "範囲の外": ("default = 6.0", "default = 99.0", "C01", "default = 99.0", "0.0〜24.0"),
    "min と max が同じ": ("max     = 24.0", "max = 0.0", "C01", "min     = 0.0", "min < max"),
    "min と max が逆": ("max     = 24.0", "max = -1", "C01", "min     = 0.0", "min < max"),
    "smooth_ms が範囲の外": ("default = 6.0", "default = 6.0\nsmooth_ms = 1001", "C01", "smooth_ms", "0〜1000"),
    "default がない": ("default = 6.0\n", "", "C01", "[[param]]", "param.default がない（drive）"),
    "極端に長い名前": ('"First Blade"', '"' + "長" * 5000 + '"', "C01", "長長", "64 文字"),
    "3 連の引用符が閉じていない": ('"First Blade"', '"""First Blade', "C01", "", "ここより上"),
    "全角の空白で字下げ": ("mix    = true", "mix　= true", "C01", "mix　=", "mix<U+3000>= true"),
    "名前が空": ('"First Blade"', '""', "C01", "[plugin]", "plugin.name"),
    "名前の前に空白": ('"First Blade"', '" First Blade"', "C01", '" First Blade"', "空白"),
    "ファイルにできない名前": ('"First Blade"', '"First/Blade"', "C01", "First/Blade", "ファイルの名前"),
    "Windows の予約名": ('"First Blade"', '"nul"', "C01", '"nul"', "機器の名前"),
    "Windows の予約名（小さい数字）": ('"First Blade"', '"com¹"', "C01", '"com¹"', "機器の名前"),
    "Windows の予約名と拡張子": ('"First Blade"', '"Com1.x"', "C01", '"Com1.x"', "機器の名前"),
    "1 つ上のフォルダ": ('"First Blade"', '".."', "C01", '".."', "「.」"),
    "隠しファイル": ('"First Blade"', '".Blade"', "C01", '".Blade"', "「.」"),
    "末尾の点": ('"First Blade"', '"Blade."', "C01", '"Blade."', "「.」"),
    "名前に改行": ('"First Blade"', '"First\\nBlade"', "C01", "First\\nBlade", "U+000A"),
    "説明にタブ": ('"歪みの量。', '"歪みの\\t量。', "C01", "歪みの\\t量", "U+0009"),
    "制御文字": ('"First Blade"', '"First\\u0007Blade"', "C01", "u0007", "U+0007"),
    "向きを変える印": ('"First Blade"', '"First\\u202eBlade"', "C01", "u202e", "U+202E"),
    "絵文字の id": ('"com.example.first-blade"', '"com.example.🗡"', "C02", "🗡", "逆ドメイン"),
    "全角の id": ('id      = "drive"', 'id = "ｄｒｉｖｅ"', "C02", "ｄｒｉｖｅ", 'id = "drive"'),
    "空白の入った id": ('id      = "drive"', 'id = "Drive Amount"', "C02", "Drive Amount", 'id = "drive_amount"'),
    "ドメインでない id": ('"com.example.first-blade"', '"first-blade"', "C02", '"first-blade"', "逆ドメイン"),
    "全角の作者コード": ('"Exmp"', '"Ｅｘｍｐ"', "C02", "Ｅｘｍｐ", 'code = "Exmp"'),
    "小文字だけの作者コード": ('"Exmp"', '"exmp"', "C02", '"exmp"', 'code = "Exmp"'),
    "バージョンの形": ('"0.1.0"', '"v1.2"', "C01", '"v1.2"', 'version = "1.2.0"'),
    "http の URL": ("https://example.com", "http://example.com", "C01", "http://", "https://example.com"),
    "クラス名に空白": ('"FirstBlade"', '"First Blade"', "C01", '= "First Blade"', 'class = "FirstBlade"'),
    "クラス名が予約語": ('"FirstBlade"', '"class"', "C01", '"class"', "クラス名"),
    "道具が使うクラス名": ('"FirstBlade"', '"Params"', "C02", '"Params"', "VOLUND か標準ライブラリの名前"),
    "標準ライブラリと同じクラス名": ('"FirstBlade"', '"std"', "C02", '"std"', "VOLUND か標準ライブラリの名前"),
    "段階の型と同じクラス名": ('"FirstBlade"', '"Shape"', "C02", 'id      = "shape"', "Shape"),
    "知らない項目": ('unit    = "dB"', 'unti = "dB"', "C01", "unti", "unit の書き間違い"),
    "知らない表": ("[ui]", "[uii]", "C01", "[uii]", "ui の書き間違い"),
    "まったく知らない項目": ("[ui]", "[ui]\ncolor = 1", "C01", "color", "知らない項目がある：ui.color"),
    "枠の Bypass は選べない": ("[frame]", "[frame]\nbypass = false", "C01", "bypass", "知らない項目"),
    "別の表の項目": ("[frame]", "[frame]\nsidechain = true", "C01", "sidechain = true", "[audio] の中"),
    "括弧が足りない": (EXAMPLE[EXAMPLE.index("[[param]]") : EXAMPLE.index("[[page]]")], "[param]\n" + DRIVE[10:], "C01", "[param]", "[param] [[param]]"),
    "括弧が多い": ("[maker]", "[[maker]]", "C01", "[[maker]]", "[maker] と書く"),
    "括弧が多い表の中": ("[maker]", "[[maker]]\ncolor = 1", "C01", "color", "消す"),
    "表ではない": ("[plugin]", "ai = true\n[plugin]", "C01", "ai = true", "[ai] の行"),
    "表の並びではない": ("[ui]\nsize", "[temper]\nallow", "C01", "allow", "[[temper.allow]]"),
    "重なった id": ('id      = "tone"', 'id = "drive"', "C02", 'id = "drive"', "行目と同じ"),
    "C++ で重なる id": ('id      = "drive"', 'id = "a.b"\nname = "A"\nhelp = "a"\nmin = 0\nmax = 1\ndefault = 0\n[[param]]\nid = "a_b"', "C02", '"a_b"', "a_b になる"),
    "C++ の予約語の id": ('id      = "drive"', 'id = "float"', "C02", '"float"', "ほかの意味"),
    "共通の枠の id": ('id      = "drive"', 'id = "volund.mix"', "C02", '"volund.mix"', "[frame]"),
    "説明がない": ('help    = "歪みの量。上げるほど倍音が増え、音が前に出る"\n', "", "C07", "[[param]]", "[[param]] に help"),
    "説明が空": ('"歪みの量。上げるほど倍音が増え、音が前に出る"', '""', "C07", "[[param]]", "param.help"),
    "log なのに 0": ("min     = 500.0", "min = 0", "C01", "min = 0", "min > 0"),
    "symlog が非対称": ("default = 6.0", 'default = 6.0\ncurve = "symlog"', "C01", "min     = 0.0", "min = -24.0"),
    "skew に k がない": ("default = 6.0", 'default = 6.0\ncurve = "skew"', "C01", "[[param]]", "param.k"),
    "k が負": ("default = 6.0", 'default = 6.0\ncurve = "skew"\nk = -1', "C01", "k = -1", "0 より大きい"),
    "lin に k": ("default = 6.0", "default = 6.0\nk = 2.0", "C01", "k = 2.0", "使えない"),
    "fader の範囲": ("default = 6.0", 'default = 6.0\ncurve = "fader"', "C01", 'curve = "fader"', "min = -100"),
    "知らない曲線": ('curve   = "log"', 'curve = "exp"', "C01", '"exp"', "symlog"),
    "段階の名前が重なる": ('["Soft", "Hard"]', '["Soft", "ＳＯＦＴ"]', "C01", "ＳＯＦＴ", "重なっている"),
    "段階が数": ('["Soft", "Hard"]', "[1, 2]", "C01", "[1, 2]", "2〜128"),
    "段階が 1 つ": ('["Soft", "Hard"]', '["Soft"]', "C01", '["Soft"]', "2〜128"),
    "段階が C++ で重なる": ('["Soft", "Hard"]', '["Soft", "a b", "a_b"]', "C01", "a_b", "a_b になる"),
    "段階が C++ の予約語": ('["Soft", "Hard"]', '["Soft", "auto"]', "C01", "auto", "Auto"),
    "段階が C++ のマクロ": ('["Soft", "Hard"]', '["Soft", "NULL"]', "C01", "NULL", "ほかの意味"),
    "段階に min": ('steps   = ["Soft", "Hard"]', 'steps = ["Soft", "Hard"]\nmin = 0', "C01", "min = 0", "使えない"),
    "段階と似ていない既定値": ('default = "Soft"', 'default = "XYZ"', "C01", '"XYZ"', 'default = "Soft"'),
    "段階にない既定値": ('default = "Soft"', 'default = "Sotf"', "C01", '"Sotf"', 'default = "Soft"'),
    "連続なのに文字の既定値": ("default = 6.0", 'default = "Soft"', "C01", 'default = "Soft"', "数で書く"),
    "effect でない分類": ('["distortion"]', '["instrument"]', "C01", "instrument", "使える分類"),
    "分類の書き間違い": ('["distortion"]', '["compresor"]', "C01", "compresor", "compressor の書き間違い"),
    "重なった分類": ('["distortion"]', '["distortion", "distortion"]', "C01", "distortion", "重なっている"),
    "構成と合わない分類": (FEATURES, FEATURES.replace("distortion", "mono").replace('["mono", "stereo"]', '["stereo"]'), "C01", "features", "audio.layouts と合わない"),
    "ページにないパラメータ": ('params = ["drive"', 'params = ["drve"', "C01", "drve", "drive の書き間違い"),
    "枠にない id": ('params = ["drive"', 'params = ["volund.mux"', "C01", "volund.mux", "volund.mix の書き間違い"),
    "枠で選んでいない Delta": ('params = ["drive"', 'params = ["volund.delta"', "C01", "volund.delta", "delta = true"),
    "ページに 9 個": ('params = ["drive", "tone"', 'params = ["drive", "a", "b", "c", "d", "e", "tone"', "C01", "params", "1〜8 個"),
    "窓の大きさ": ("[560, 320]", "[560]", "C01", "[560]", "200〜4000"),
    "ない検査をゆるめる": ("[ui]", '[[temper.allow]]\ncheck = "S99"\nvalue = -100\nreason = "r"\n[ui]', "C01", "S99", "検査の番号"),
    "基準が無限": ("[ui]", '[[temper.allow]]\ncheck = "S01"\nvalue = inf\nreason = "r"\n[ui]', "C01", "value = inf", "有限"),
    "ゆるめる理由がない": ("[ui]", '[[temper.allow]]\ncheck = "S01"\nvalue = -100\n[ui]', "C01", "[[temper.allow]]", "temper.allow.reason"),
    "readout の id が重なる": ("[ui]", '[[readout]]\nid = "gr"\nname = "A"\n[[readout]]\nid = "gr" # 2\nname = "B"\n[ui]', "C02", "# 2", "重なっている"),
}


def quoted(head: str, length: int) -> str:
    return '"' + head.ljust(length, "a") + '"'


def names(count: int) -> str:
    return "[" + ", ".join(f'"N{i}"' for i in range(count)) + "]"


# 項目: (直す前, 値 → 直したあと, 通る端の値, 通らない隣の値)
LIMITS = {
    "plugin.id": ('"com.example.first-blade"', lambda n: quoted("com.example.", n), (128,), (129,)),
    "plugin.name": ('"First Blade"', lambda n: quoted("F", n), (1, 64), (65,)),
    "plugin.version": ('"0.1.0"', lambda n: '"0.1.' + "1" * (n - 4) + '"', (32,), (33,)),
    "plugin.class": ('"FirstBlade"', lambda n: quoted("F", n), (1, 64), (65,)),
    "plugin.summary": (re.search('summary  = (".*")', EXAMPLE)[1], lambda n: quoted("s", n), (1, 200), (201,)),
    "plugin.features": ('["distortion"]', str, ('["filter", "reverb"]',), ("[]", "[1]")),
    "maker.name": ('"Example Audio"', lambda n: quoted("m", n), (1, 64), (65,)),
    "maker.code": ('"Exmp"', lambda n: quoted("E", n), (4,), (3, 5)),
    "maker.url": ('"https://example.com"', lambda n: quoted("https://example.com/", n), (255,), (256,)),
    "formats.build": ('["clap", "vst3", "au", "aax"]', str, ('["clap"]',), ("[]", '["clap", "clap"]', '["exe"]')),
    "audio.layouts": ('["mono", "stereo"]', str, ('["mono"]',), ("[]", '["mono", "mono"]', '["quad"]')),
    "param.id": ('"drive"', lambda n: quoted("d", n), (1, 64), (65,)),
    "param.name": ('name    = "Drive"', lambda n: "name = " + quoted("d", n), (1, 32), (33,)),
    "param.help": ('"歪みの量。上げるほど倍音が増え、音が前に出る"', lambda n: quoted("h", n), (1, 200), (201,)),
    "param.min（log）": ("min     = 500.0", "min = {}".format, ("1e-3", "1.2e-38"), (0, -1)),
    "param.min": ("min     = 0.0", "min = {}".format, ("-3.4028234e38", "-0.0", "-1.2e-38"), ("-3.4028236e38", "-1.1e-38")),
    "param.default": ("default = 6.0", "default = {}".format, ("0.0", "24.0"), (-0.1, 24.1)),
    "param.help の改行": ('"歪みの量。上げるほど倍音が増え、音が前に出る"', str, ('"a\\nb"', '"""\na\nb\n"""'), ('"a\\tb"', '"\\n"')),
    "param.max": ("max     = 24.0", "max = {}".format, ("3.4028234e38",), ("3.4028236e38", "0.0")),
    "param.smooth_ms": ("default = 6.0", "default = 6.0\nsmooth_ms = {}".format, (0, 1000), (-1, 1000.1)),
    "param.k": ("default = 6.0", 'default = 6.0\ncurve = "skew"\nk = {}'.format, ("1.2e-38", "3.4e38"), (0, "1.1e-38", "3.5e38")),
    "param.unit": ('"dB"', lambda n: quoted("d", n), (1, 16), (17,)),
    "param.min_label": ("default = 6.0", lambda n: "default = 6.0\nmin_label = " + quoted("m", n), (1, 32), (33,)),
    "param.max_label": ("default = 6.0", lambda n: "default = 6.0\nmax_label = " + quoted("m", n), (1, 32), (33,)),
    "param.short": ("default = 6.0", "default = 6.0\nshort = {}".format, ('["Drv", "Dr"]', '["D"]'), ("[]", '["Dr", "Drv"]', f"[{quoted('D', 33)}]")),
    "param.steps の数": ('["Soft", "Hard"]\ndefault = "Soft"', lambda n: names(n) + '\ndefault = "N0"', (2, 128), (1, 129)),
    "param.steps の名前": ('"Hard"', lambda n: quoted("H", n), (1, 32), (33,)),
    "page.name": ('"Main"', lambda n: quoted("M", n), (1, 32), (33,)),
    "page.params": (re.search(r"params = (\[.*\])", EXAMPLE)[1], str, ('["drive"]',), ("[]", '["drive", "drive"]')),
    "page.params の数": ("[ui]", lambda n: "".join(map(param, range(n))) + '[[page]]\nname = "A"\nparams = ' + names(n).replace("N", "p") + "\n[ui]", (1, 8), (9,)),
    "readout.name": ("[ui]", lambda n: '[[readout]]\nid = "gr"\nname = ' + quoted("G", n) + "\n[ui]", (1, 32), (33,)),
    "readout.unit": ("[ui]", lambda n: '[[readout]]\nid = "gr"\nname = "G"\nunit = ' + quoted("d", n) + "\n[ui]", (1, 16), (17,)),
    "action.name": ("[ui]", lambda n: '[[action]]\nid = "a"\nhelp = "h"\nthread = "main"\nname = ' + quoted("L", n) + "\n[ui]", (1, 32), (33,)),
    "temper.allow.reason": ("[ui]", lambda n: '[[temper.allow]]\ncheck = "S01"\nvalue = -100\nreason = ' + quoted("r", n) + "\n[ui]", (1, 200), (201,)),
    "ui.size": ("[560, 320]", str, ("[200, 4000]",), ("[199, 320]", "[560, 4001]", "[560, 320, 1]", '["560", 320]')),
    "ui.zoom": ("[560, 320]", "[560, 320]\nzoom = {}".format, ("[1, 1000]", "[100, 100]"), ("[0, 100]", "[100, 1001]", "[100]", "[200, 75]")),
}


class Project(Case):
    def test_example(self) -> None:
        product, report = self.load(EXAMPLE)
        self.assertEqual(errors(report), [])
        self.assertEqual([p["title"] for p in report.problems], ["ui はまだ使えない"])
        self.assertEqual([p.id for p in product.params], ["volund.bypass", "volund.mix", "volund.output", "drive", "tone", "shape"])
        tone, shape = product.params[4:]
        self.assertEqual((tone.min, tone.max, tone.default, tone.curve, tone.unit, tone.smooth_ms), (500, 20000, 12000, "log", "Hz", 20))
        self.assertEqual((shape.steps, shape.default), (("Soft", "Hard"), 0))
        self.assertEqual(product.formats, ("clap", "vst3", "au", "aax"))

    def test_mistakes(self) -> None:
        for name, (old, new, code, where, say) in MISTAKES.items():
            with self.subTest(name):
                self.assertIn(old, EXAMPLE)
                text = EXAMPLE.replace(old, new, 1)
                _, report = self.load(text)
                found = [p for p in errors(report) if where in text.split("\n")[p["where"]["line"] - 1] and say in " ".join(map(str, p.values()))]
                self.assertEqual([p["code"] for p in found], [code], report.lines())

    def test_limits(self) -> None:
        for name, (old, make, good, bad) in LIMITS.items():
            for value in good + bad:
                with self.subTest(name, value=value):
                    self.assertIn(old, EXAMPLE)
                    _, report = self.load(EXAMPLE.replace(old, make(value)))
                    self.assertEqual(bool(errors(report)), value in bad, report.lines())

    def test_english(self) -> None:
        """英語で出したとき、利用者が書いた文字のほかに日本語が混ざらない"""
        set_language("en")
        for name, (old, new, *_) in MISTAKES.items():
            with self.subTest(name):
                _, report = self.load(EXAMPLE.replace(old, new, 1))
                for problem in report.problems:
                    said = {key: problem[key] for key in ("title", "expected", "why", "fix") if key in problem}
                    if not re.search(JAPANESE, problem.get("found", "") + new):
                        self.assertNotRegex(" ".join(said.values()), JAPANESE)

    def test_every_problem_at_once(self) -> None:
        text = EXAMPLE.replace('"0.1.0"', '"1"').replace("min     = 0.0", "min = 30").replace('"Exmp"', '"no"').replace('"drive", "tone"', '"a", "b"')
        _, report = self.load(text)
        self.assertEqual(len(errors(report)), 5)
        lines = [p["where"]["line"] for p in report.problems]
        self.assertEqual(lines, sorted(lines))
        self.assertIn("5", report.summary)

    def test_empty(self) -> None:
        top = "plugin.id plugin.name plugin.version plugin.class plugin.summary plugin.features maker.name maker.code"
        more = (
            " param.id param.name param.help param.min param.max param.default page.name page.params readout.id readout.name"
            " action.id action.name action.help action.thread temper.allow.check temper.allow.value temper.allow.reason"
        )
        for text, items in (("", top), ("[[param]]\n[[page]]\n[[readout]]\n[[action]]\n[[temper.allow]]\n", top + more)):
            with self.subTest(text):
                said = [p["title"] for p in errors(self.load(text)[1])]
                self.assertEqual(sorted(said), sorted(f"{item} がない" for item in items.split()))

    def test_defaults(self) -> None:
        """書かなかった項目の値"""
        text = "".join(line for line in EXAMPLE[: EXAMPLE.index("[[param]]")].splitlines(True) if not line.startswith(("build", "layouts", "sidechain", "mix", "output")))
        product, report = self.load(text + param(0))
        self.assertIsNotNone(product, report.lines())
        self.assertEqual((product.formats, product.layouts, product.sidechain), (("clap", "vst3", "au"), ("mono", "stereo"), False))
        bypass, p = product.params
        self.assertEqual((p.curve, p.unit, p.min_label, p.max_label, p.short, p.smooth_ms, p.automate, p.restart), ("lin", "", None, None, (), 20, True, False))
        self.assertEqual((bypass.id, bypass.automate, bypass.restart, bypass.frame, p.frame), ("volund.bypass", True, False, True, False))

    def test_frame(self) -> None:
        product, report = self.load(EXAMPLE.replace("[frame]", "[frame]\ndelta = true\nautogain = true"))
        self.assertIsNotNone(product, report.lines())
        self.assertEqual([p.id for p in product.params if p.frame], [f"volund.{key}" for key in ("bypass", "mix", "output", "autogain", "delta")])

    def test_typed_steps(self) -> None:
        """src/runtime/values.cpp の normalized と同じ見分け方"""
        self.assertEqual(project._as_typed("　！Ａ～−　Ｂ "), "!a~- b")

    def test_too_many_params(self) -> None:
        text = "\n".join(line for line in EXAMPLE.split("[[param]]")[0].split("\n") if line)
        product, report = self.load(text + "".join(map(param, range(1024))))
        self.assertEqual(len(product.params), 3 + 1024, errors(report))
        self.assertEqual(len(product.pages), 129)  # 製品のもの 1024 個と Mix・Output を 8 個ずつ
        self.assertEqual([page.name for page in product.pages[:3]], ["Main", "Main 2", "Main 3"])
        self.assertEqual({len(page.params) for page in product.pages[:-1]}, {8})
        self.assertEqual((product.pages[1].params[0], product.pages[-1].params), ("p8", ("volund.mix", "volund.output")))
        text += "".join(map(param, range(1025)))
        _, report = self.load(text)
        (problem,) = errors(report)
        self.assertEqual((problem["code"], problem["found"]), ("C01", "1025"))
        self.assertEqual(text.split("\n")[problem["where"]["line"]], 'id = "p1024"')

    def test_file(self) -> None:
        for content, line in (
            (b"a = 1\nb = 2\nc = '\xff'\n", 3),
            (b"x = " + b"[" * 100_000, None),
            (b"x = " + b"1" * 5000, None),
            (b"\xef\xbb\xbf[plugin]\r\nid = 1\r\n", 2),
        ):
            with self.subTest(content[:20]):
                (self.root / "volund.toml").write_bytes(content)
                product, report = self.read()
                self.assertIsNone(product)
                self.assertIn(line, [p["where"].get("line") for p in report.problems])

    def test_broken_toml(self) -> None:
        """tomllib が出す文のすべてに、日本語の原因が付く。英語が混ざらない"""
        broken = """a = NaN|a = 2024-02-30T25:00:00|a|= 1|[a.]|a b|a = 6dB|a = 1\na = 2|a = {b = 1, b = 2}|[a]\n[a]|[a]\nb.c = 1\n[a.b]|[a.b]\n[a]\nb.c = 1
            a = {b = 1}\na.c = 1|a = []\n[[a]]|[a|[[a]|a = [1|a = {b = 1|a = "x|a = "x\nb = 1|a = 'x|a = 'x\nb = 'y'|a = \'\'\'x|a = \"\"\"x
            a = "\x01"|a = '\x01'|# \x01|a = "\\m"|a = "\\Users"|a = "\\ud800\""""
        for text in [*re.split(r"\||\n {12}", broken), "a = " + "1" * 5000]:
            with self.subTest(text[:40]):
                with self.assertRaises(ValueError):
                    tomlfile.tomllib.loads(text)
                (problem,) = self.load(text)[1].problems
                self.assertRegex(problem["why"], JAPANESE)

    def test_missing(self) -> None:
        self.assertIn("volund new", self.json("check", code=2)["problems"][0]["fix"])
        (self.root / "volund.toml").mkdir()
        (problem,) = self.json("check", code=2)["problems"]
        self.assertEqual((problem["code"], problem["title"]), ("C01", "volund.toml を読めない"))

    def test_missing_item_points_at_its_table(self) -> None:
        text = EXAMPLE.replace("default = 12000.0\n", "")
        (problem,) = errors(self.load(text)[1])
        self.assertEqual(text.split("\n")[problem["where"]["line"]], 'id      = "tone"')  # [[param]] の次の行

    def test_found_is_short_and_readable(self) -> None:
        (problem,) = errors(self.load(EXAMPLE.replace('"First Blade"', '"' + "長" * 5000 + '"'))[1])
        self.assertEqual(problem["found"], '"' + "長" * 76 + "...")

    def test_not_yet(self) -> None:
        text = EXAMPLE.replace("sidechain = false", 'sidechain = true\nmidi_in = true\nlive = "bypass"\nreplay = true')
        text += '[[readout]]\nid = "gr"\nname = "GR"\nkind = "gain-reduction"\n[[action]]\nid = "learn"\nname = "Learn"\nhelp = "聴く"\nthread = "audio"\n'
        text += "[ai]\nconnect = true\n[sign]\na = 1\n[ship]\n[license]\n"
        text = text.replace('unit    = "dB"', 'unit = "dB"\nshort = ["Drive", "Drv"]')
        product, report = self.load(text)
        self.assertIsNotNone(product, report.lines())
        names = {p["title"].split(" ")[0] for p in report.problems if p["severity"] == "warning"}
        expected = {"audio.midi_in", "audio.live", "param.short", "readout", "action", "ui", "ai.connect", "sign", "ship", "license"}
        self.assertEqual(names, expected)

        off = EXAMPLE.split("[ui]")[0].replace("sidechain = false", "midi_in = false\nreplay = false") + "[ai]\nconnect = false\n"
        self.assertEqual(self.load(off)[1].problems, [])

    def test_curves(self) -> None:
        text = EXAMPLE.split("[[param]]")[0]
        ranges = {
            "lin": (-1, 1, 0, ""),
            "log": (20, 20000, 1000, ""),
            "skew": (0, 10, 1, "k = 2.5"),
            "symlog": (-8, 8, 0, ""),
            "fader": (-100, 10, 0, 'unit = "dB"'),
        }
        for curve, (low, high, default, more) in ranges.items():
            text += f'[[param]]\nid = "{curve}"\nname = "{curve}"\nhelp = "試し"\nmin = {low}\nmax = {high}\ndefault = {default}\ncurve = "{curve}"\n{more}\n'
        product, report = self.load(text)
        self.assertIsNotNone(product, report.lines())
        own = {p.id: p for p in product.params if not p.frame}
        self.assertEqual((own["skew"].k, own["symlog"].k, own["fader"].min_label), (2.5, 2000, "Off"))

    def test_line_numbers(self) -> None:
        text = 'a = """\n[x]\n"""  # " [\nb = [\n  1, # ]\n  {c = \'#\'},\n]\n\n[[t]]\nd.e = 1\n[[t.u]]\nf = 2\n[[t]]\n[t.v]\ng = 3\n'
        lines = tomlfile._line_numbers(text)
        expected = {("a",): 1, ("b", 1, "c"): 4, ("t", 0): 9, ("t", 0, "d", "e"): 10, ("t", 0, "u", 0, "f"): 12, ("t", 1): 13, ("t", 1, "v", "g"): 15}
        self.assertEqual({key: lines.get(key) for key in expected}, expected)


if __name__ == "__main__":
    unittest.main()
