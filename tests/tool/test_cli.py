"""コマンドの共通の決まり（docs/spec.md 13・14 章）と explain"""

import ast
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

from helper import ENV, EXAMPLE, JAPANESE, ROOT, SPEC, Case
from volund import VERSION, check, cli, explain, temper
from volund.report import BUILD, FAILED, MISSING, OK, PERSON, STOPPED, USAGE

KEYS = ["volund", "command", "ok", "summary", "relaxed", "problems", "skipped", "files"]


class Command(Case):
    def test_json_only_and_exit_codes(self) -> None:
        """どんな終わり方でも、標準出力は JSON だけ。終了コードと ok が合う"""
        for args, code, command in (
            (["--version"], 0, "volund"),
            (["--help"], 0, "volund"),
            (["check", "--help"], 0, "check"),
            ([], 2, "volund"),
            (["chek"], 2, "chek"),
            (["check", "--bad"], 2, "check"),
            (["check", "extra"], 2, "check"),
            (["check", "--lang", "fr"], 2, "check"),
            (["check", "-C", "ない"], 2, "check"),
            (["check"], 2, "check"),
            (["forge"], 2, "forge"),
            (["build"], 2, "forge"),
            (["forge", "--format", "exe"], 2, "forge"),
            (["doctor"], 2, "doctor"),
            (["explain"], 2, "explain"),
            (["explain", "Z01"], 2, "explain"),
            (["explain", "C01"], 0, "explain"),
            (["new", "Bad Name"], 2, "new"),
        ):
            with self.subTest(args):
                data = self.json(*args, code=code)
                self.assertEqual(list(data)[: len(KEYS)], KEYS)
                self.assertEqual((data["volund"], data["command"]), (VERSION, command))
                self.assertEqual([p["severity"] for p in data["problems"]].count("error") > 0, code > 0)
                self.assertTrue(data["summary"])  # AI は、まずここを読む
                self.assertEqual(self.volund("--json", *args).returncode, code)  # コマンドの前に書いてもよい

    def test_exit_code_numbers(self) -> None:
        """docs/spec.md 13 章の表"""
        table = SPEC.split("\n## 13. ")[1].split("\n## 14. ")[0]
        listed = [int(n) for n in re.findall(r"^\| (\d+) \|", table, re.M)]
        self.assertEqual(listed, [OK, FAILED, USAGE, MISSING, BUILD, PERSON, STOPPED])

    def test_display(self) -> None:
        """端末に出る文。問題は標準エラー出力、まとめは標準出力"""
        self.write()
        note = (
            "volund.toml:57: 注意 C01: ui はまだ使えない\n  原因: 画面が、まだできていない\n  直し方: 書いたままでよい。今は何も変わらない\n"
            "未実施 C04: ほかの製品との重なりは、--all <フォルダ> で調べる\n"
        )
        self.assertEqual(self.inside("check"), (0, "7 項目中 6 合格、0 不合格、1 未実施\n", note))
        self.assertEqual(self.inside("check", "--quiet"), (0, "", ""))
        self.assertEqual(self.inside("seal"), (2, "", "エラー usage: volund seal は、まだ作っていない\n"))  # 同じ文を 2 回出さない

        self.edit("[ui]\nsize = [560, 320]\n", "")
        self.edit("max     = 24.0", "max = true")
        wrong = 'volund.toml:33: エラー C01: param.max の値が正しくない（drive）\n  見つかった値: true\n  正しい値: 有限の数。0 か、大きさが 1.2e-38〜3.4e38\n  直し方: max = 24.0 のように書く\n'
        self.assertEqual(self.inside("check"), (2, "volund.toml に直す所が 1 ある\n", wrong))
        self.assertEqual(self.inside("check", "--quiet"), (2, "", wrong))
        wrong = "volund.toml:33: error C01: param.max has a wrong value (drive)\n  found: true\n  expected: a finite number: 0, or between 1.2e-38 and 3.4e38 in size\n  fix: write it like max = 24.0\n"
        self.assertEqual(self.inside("check", "--lang", "en"), (2, "1 error(s) in volund.toml\n", wrong))

        data = self.json("check", code=2)
        self.assertEqual(data["problems"][0]["where"], {"file": "volund.toml", "line": 33})
        self.assertEqual(data["problems"][0]["explain"], "volund explain C01")
        self.assertIn("値が正しくない", self.volund("check", "--json").stdout)  # \\u の形にしない
        self.assertNotIn("explain", self.json("chek", code=2)["problems"][0])

    def test_not_yet(self) -> None:
        for name in cli.COMMANDS:
            if not (ROOT / "tool" / "volund" / f"{name}.py").exists():
                self.assertEqual(self.json(name, "--any", code=2)["summary"], f"volund {name} は、まだ作っていない")
        self.assertEqual(self.json("dev", "--lang", "en", code=2)["summary"], "volund live is not implemented yet")
        self.assertIn("volund live は、まだ作っていない", self.volund("live", "--quiet").stderr)

    def test_help(self) -> None:
        for lang in ("ja", "en"):
            for name in ("", "new", "check", "forge", "explain"):
                with self.subTest(name, lang=lang):
                    with mock.patch.dict(ENV, FORCE_COLOR="1"):
                        done = self.volund(*filter(None, (name, "--help", "--lang", lang)))
                    self.assertEqual((done.returncode, done.stderr), (0, ""))
                    self.assertNotIn("\x1b", done.stdout)  # Python 3.14 からは、端末だと色を付ける
                    self.assertEqual(re.search(JAPANESE, done.stdout) is None, lang == "en")
                    for option in ("--json", "--quiet", "--lang", "-C DIR", "--help"):
                        self.assertIn(option, done.stdout)
        self.assertTrue(all(name in self.volund("--help").stdout for name in cli.COMMANDS))

    def test_mistakes(self) -> None:
        self.assertIn("volund check の書き間違い", self.volund("chek").stderr)
        self.assertIn("知らない指定がある：--qui", self.volund("check", "--qui").stderr)  # 縮めた形は、先のバージョンで意味が変わる
        self.assertIn("知らない指定がある：--bad", self.volund("check", "--bad").stderr)
        self.assertIn("unrecognized arguments: --bad", self.volund("check", "--bad", "--lang", "en").stderr)
        self.assertIn("--lang に 'fr' は使えない", self.volund("--lang", "fr", "check").stderr)
        self.assertIn("知らない指定がある：--bad", self.volund("--lang", "en", "check", "--bad", "--lang=ja").stderr)  # あとに書いたほう

    def test_folder(self) -> None:
        (self.root / "中").mkdir()
        self.write()
        self.assertEqual(self.volund("-C", "中", "check").returncode, 2)
        self.assertEqual(self.volund("check", "-C", str(self.root)).returncode, 0)
        self.assertEqual(self.volund("-C", "中", "check", "-C", ".").returncode, 0)  # あとに書いたほうを使う
        with mock.patch.object(cli.Path, "cwd", side_effect=FileNotFoundError(2, "No such file or directory")):  # 今いるフォルダが消された
            code, out, _ = self.inside("check", "--json")
        self.assertEqual((code, json.loads(out)["problems"][0]["title"]), (2, "フォルダを開けない：."))

    def test_long_output(self) -> None:
        many = "".join(f'[[param]]\nid = "p{i}"\n' for i in range(100))
        self.write(EXAMPLE.split("[[param]]")[0] + many)
        done = self.volund("check")
        self.assertLessEqual(len((done.stdout + done.stderr).splitlines()), 60)
        self.assertIn("全部は build/log/check.txt", done.stderr)
        full = (self.root / "build" / "log" / "check.txt").read_text(encoding="utf-8")
        self.assertEqual(len(re.findall("^volund.toml:", full, re.M)), 500)
        self.assertEqual(len(self.json("check", code=2)["problems"]), 500)
        shutil.rmtree(self.root / "build")
        (self.root / "build").touch()
        self.assertIn("に書けない", self.volund("check").stderr)

    def test_long_output_with_odd_names(self) -> None:
        """ファイルの名前には、改行も、UTF-8 でない文字も入る"""

        def many(args, report) -> None:
            for _ in range(40):
                report.problem("C06", "a\nb \udcff")

        with mock.patch.object(check, "run", side_effect=many):
            code, out, err = self.inside("check")
        self.assertEqual((code, len((out + err).splitlines()) <= 60), (1, True))
        self.assertIn("b \\udcff", (self.root / "build" / "log" / "check.txt").read_text(encoding="utf-8"))

    def test_closed_pipe(self) -> None:
        """「| head」のように、読む側が先に閉じても、エラーを出さない"""
        child = subprocess.Popen([sys.executable, str(ROOT / "bin" / "volund"), "--help"], env=ENV, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        child.stdout.close()
        self.assertEqual((child.stderr.read(), child.wait()), (b"", 0))
        child.stderr.close()

    @unittest.skipUnless(Path("/dev/full").exists(), "/dev/full がない")
    def test_full_disk(self) -> None:
        with open("/dev/full", "w") as full:
            command = [sys.executable, str(ROOT / "bin" / "volund"), "--version"]
            done = subprocess.run(command, env=ENV, stdout=full, stderr=subprocess.PIPE, encoding="utf-8")
        self.assertEqual((done.returncode, len(done.stderr.splitlines())), (1, 1))
        self.assertIn("書き出せない", done.stderr)

    @unittest.skipIf(sys.platform == "win32", "合図を送れない")
    def test_stop(self) -> None:
        """いつ止めても、JSON を 1 つ出して 130 で終わる"""
        pretend = """import os, runpy, sys
class Finder:
    def find_spec(self, name, *_):
        if name == "volund.cli": os.kill(os.getpid(), int(sys.argv.pop(1)))
sys.meta_path.insert(0, Finder())
del sys.argv[0]
runpy.run_path(sys.argv[0], run_name="__main__")"""
        for number in (signal.SIGINT, signal.SIGTERM):
            with self.subTest("読み込んでいる間", number=number):
                command = [sys.executable, "-c", pretend, str(ROOT / "bin" / "volund"), str(int(number)), "check", "--json"]
                done = subprocess.run(command, cwd=self.root, env=ENV, capture_output=True, encoding="utf-8")
                self.assertEqual((done.returncode, done.stderr), (130, ""))
                self.assertEqual(json.loads(done.stdout)["summary"], "途中で止めた")

        cleaned = []

        def twice(args, report) -> None:
            try:
                os.kill(os.getpid(), signal.SIGINT)
            finally:  # 片付けている間に、もう一度
                os.kill(os.getpid(), signal.SIGTERM)
                cleaned.append(True)

        with mock.patch.object(check, "run", side_effect=twice):
            code, out, err = self.inside("check", "--json")
        self.assertEqual((code, json.loads(out)["summary"], err, cleaned), (130, "途中で止めた", "", [True]))

    def test_failures_inside(self) -> None:
        """道具の中の失敗と、途中で print したもの"""

        def check_with(**behavior) -> tuple[int, dict, str]:
            with mock.patch.object(check, "run", **behavior):
                code, out, err = self.inside("check", "--json")
            return code, json.loads(out), err

        self.write()
        code, data, err = check_with(side_effect=ZeroDivisionError("試し"))
        self.assertEqual((code, data["ok"], data["problems"][0]["code"]), (1, False, "internal"))
        self.assertIn("ZeroDivisionError: 試し", data["problems"][0]["title"])
        self.assertIn("Traceback", err)
        code, data, err = check_with(side_effect=KeyboardInterrupt)
        self.assertEqual((code, data["summary"], err), (130, "途中で止めた", ""))
        code, data, err = check_with(side_effect=lambda args, report: print("途中の知らせ"))
        self.assertEqual((code, data["ok"], err), (0, True, "途中の知らせ\n"))
        with mock.patch.object(cli.importlib, "import_module", side_effect=ModuleNotFoundError("No module named 'x'", name="x")):
            code, out, _ = self.inside("check", "--json")
        self.assertEqual((code, json.loads(out)["problems"][0]["code"]), (1, "internal"))  # 「まだ作っていない」と間違えない

    def test_old_python(self) -> None:
        """3.11 より古い Python でも、読めて、必要なバージョンを言って終わる"""
        script = str(ROOT / "bin" / "volund")
        for path in (script, ROOT / "tool" / "volund" / "__init__.py"):
            ast.parse(Path(path).read_text(encoding="utf-8"), feature_version=(3, 7))
        pretend = "import runpy, sys; sys.version_info = (3, 9, 6); sys.argv = sys.argv[1:]; runpy.run_path(sys.argv[0], run_name='__main__')"
        done = subprocess.run([sys.executable, "-c", pretend, script, "check", "--json"], env=ENV, capture_output=True, encoding="utf-8")
        self.assertEqual(done.returncode, 3)
        self.assertEqual(sorted(json.loads(done.stdout)), sorted(KEYS))
        self.assertIn("3.11", done.stderr)


class Explain(Case):
    def test_every_code(self) -> None:
        chapter = SPEC.split("\n## 15. ")[1].split("\n## 16. ")[0]
        listed = re.findall(r"^\| ([CSPRUF]\d\d) \|", chapter, re.M)
        entries = explain.load()
        self.assertEqual(list(entries), listed)
        self.assertEqual(len(listed), 47)
        for lang, off in (("ja", "今は動かない: "), ("en", "Does not run now: ")):
            for code in entries:
                with self.subTest(code, lang=lang):
                    done, out, err = self.inside("explain", code.lower(), "--lang", lang)
                    self.assertEqual((done, err), (0, ""))
                    self.assertTrue(out.startswith(code + " "))
                    self.assertLessEqual(len(out.splitlines()), 60)
                    if lang == "en":
                        self.assertNotRegex(out, JAPANESE)
                    data = json.loads(self.inside("explain", code, "--lang", lang, "--json")[1])["check"]
                    self.assertTrue(all(data[key] for key in ("title", "why", "fix", "example")))
                    self.assertEqual((out.split("\n")[1].startswith(off), "not_yet" in data), (code in temper.NOT_YET,) * 2)
        self.assertLessEqual(set(temper.NOT_YET), set(entries))


if __name__ == "__main__":
    unittest.main()
