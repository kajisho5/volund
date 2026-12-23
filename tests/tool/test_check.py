"""volund check（docs/spec.md 15 章の C、4 章の --break）"""

import json
import os
import re
import subprocess
import sys
import unittest
from collections.abc import Callable
from pathlib import Path
from unittest import mock

from helper import ENV, EXAMPLE, ROOT, SPEC, Case
from volund import check, lock
from volund.report import Report, Stop

FREE = EXAMPLE.replace(', "aax"', "")  # AAX を作らないので C05 は飛ばす
SECOND = EXAMPLE.replace("com.example.first-blade", "com.example.second-blade").replace("First Blade", "Second Blade")
KEY = "-----BEGIN " + "PRIVATE KEY-----\n"


def found(data: dict, severity: str = "error") -> list[tuple]:
    return [(p["code"], p["where"]["file"]) for p in data["problems"] if p["severity"] == severity]


def own_terminal() -> None:
    """打った Ctrl+C が届くように、つないだ端末を自分のものにする"""
    import fcntl
    import termios

    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


class Check(Case):
    def test_example(self) -> None:
        self.write()
        data = self.json("check", code=0)
        self.assertEqual(data["summary"], "7 項目中 6 合格、0 不合格、1 未実施")
        self.assertEqual([s["code"] for s in data["skipped"]], ["C04"])
        self.assertEqual(self.json("check", "--lang", "en", code=0)["summary"], "7 checks: 6 passed, 0 failed, 1 skipped")
        self.assertEqual(self.volund("check", "--quiet").stdout, "")

    def test_exit_codes(self) -> None:
        self.write(FREE.replace('"0.1.0"', '"1"'))
        self.assertEqual(found(self.json("check", code=2)), [("C01", "volund.toml")])
        self.write(FREE)
        (self.root / "volund.lock").write_text("format = ", encoding="utf-8")
        data = self.json("check", code=1)
        self.assertEqual(found(data), [("C03", "volund.lock")])
        self.assertEqual(data["summary"], "7 項目中 4 合格、1 不合格、2 未実施")

    # ---- C06 ----

    def test_forbidden_files(self) -> None:
        self.write(FREE)
        for name, content in {
            "sdk/aax-sdk-2-9-0/Interfaces/a.txt": "",
            "sdk/aax-sdk-2-9-0/Interfaces/b.txt": "",
            "src/AAX_Exports.cpp": "",
            ".env": "",
            ".env.example": "",
            "鍵/配布 用.p12": "",
            "notes.txt": "memo\n" + KEY,
            "build/x.pem": "",
            ".cache/x.pem": "",
            "src/env.cpp": "",
        }.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(content, encoding="utf-8")
        data = self.json("check", code=1)
        self.assertEqual(found(data), [("C06", ".env"), ("C06", "notes.txt"), ("C06", "sdk/aax-sdk-2-9-0/Interfaces/a.txt")])
        self.assertEqual([p["title"].split("が、")[0] for p in data["problems"] if p["code"] == "C06"], ["鍵や秘密の設定", "秘密鍵", "AAX の SDK"])

    def test_forbidden_files_with_git(self) -> None:
        """git の中では、コミットされうるものだけを見る"""
        self.git("init", "-q")
        self.write(FREE)
        (self.root / ".gitignore").write_text(".env\n", encoding="utf-8")
        (self.root / ".env").touch()
        (self.root / "build").mkdir()
        (self.root / "build" / "配布.pem").touch()
        self.assertEqual(found(self.json("check", code=1)), [("C06", "build/配布.pem")])
        (self.root / "build" / "配布.pem").unlink()
        self.git("add", "-f", ".env")
        self.assertEqual(found(self.json("check", code=1)), [("C06", ".env")])

    def test_unreadable_file(self) -> None:
        self.write(FREE)
        (self.root / "locked.txt").write_text(KEY, encoding="utf-8")
        read = Path.read_bytes

        def refuse(path: Path) -> bytes:  # Windows で、ほかのアプリが開いているとき
            if path.name == "locked.txt":
                raise PermissionError(13, "Permission denied", str(path))
            return read(path)

        report = Report("check")
        with mock.patch.object(Path, "read_bytes", refuse):
            check.inspect(self.root, report)
        self.assertEqual([(p["code"], p["severity"], p["where"]["file"]) for p in report.problems if p["code"] == "C06"], [("C06", "warning", "locked.txt")])

    # ---- C03 と git ----

    def test_without_git(self) -> None:
        self.write(FREE)
        report = Report("check")
        with mock.patch.dict(os.environ, PATH=str(self.root)):
            check.inspect(self.root, report)
        self.assertEqual([p for p in report.problems if p["code"] == "C03"], [])
        self.assertTrue((self.root / lock.FILE).exists())

    def test_git_that_does_not_work(self) -> None:
        """リポジトリの中なのに git が使えないときは、比べていないことを言う"""
        self.git("init", "-q")
        self.write(FREE)
        for env, why in (
            ({"PATH": str(self.root)}, "git"),
            ({"GIT_TEST_ASSUME_DIFFERENT_OWNER": "1"}, "safe.directory"),  # コンテナの中では、フォルダの持ち主が違うことが多い
        ):
            with self.subTest(why), mock.patch.dict(os.environ, env):
                report = Report("check")
                check.inspect(self.root, report)
                (problem,) = (p for p in report.problems if p["code"] == "C03")
                self.assertEqual(problem["severity"], "warning")
                self.assertIn(why, problem["why"])

    def test_forgotten_lock(self) -> None:
        self.git("init", "-q")
        self.write(FREE)
        self.json("check", code=0)
        self.git("add", "volund.toml")
        self.git("commit", "-q", "-m", "test")
        self.assertEqual(found(self.json("check", code=1)), [("C03", "volund.lock")])
        self.git("add", "volund.lock")
        self.assertEqual(found(self.json("check", code=1)), [("C03", "volund.lock")])
        self.git("commit", "-q", "-m", "test")
        self.json("check", code=0)

        self.edit("[frame]", "[frame]\ndelta = true")
        self.json("check", code=0)  # どちらも書き換えている途中
        self.git("commit", "-q", "-m", "test", "volund.toml")
        self.assertEqual(found(self.json("check", code=1)), [("C03", "volund.lock")])
        self.git("commit", "-q", "-m", "test", "volund.lock")
        self.json("check", code=0)

    # ---- C05 ----

    def test_aax(self) -> None:
        self.write(EXAMPLE.replace('["distortion"]', '["example-audio:odd"]').replace(', "volund.mix"', "").replace('name    = "Shape"', 'name = "Drive"'))
        data = self.json("check", code=1)
        self.assertEqual(found(data), [("C05", "volund.toml")] * 3)
        self.assertEqual([p.get("found") for p in data["problems"] if p["severity"] == "error"], ["example-audio:odd", "volund.mix", "drive, shape"])

    # ---- C04 ----

    def products(self, **texts: str) -> None:
        for name, text in texts.items():
            (self.root / "製品" / name).mkdir(parents=True)
            (self.root / "製品" / name / "volund.toml").write_text(text, encoding="utf-8")

    def test_all(self) -> None:
        self.products(a=EXAMPLE, b=SECOND, c=EXAMPLE.replace("com.example.first-blade", "com.example.c").replace("First Blade", "FIRST blade"))
        data = self.json("check", "--all", "製品", code=1)
        self.assertEqual(found(data), [("C04", "c/volund.toml")])
        self.assertEqual(data["summary"], "製品 3 個中 2 個合格")

        for name in ("sdk/aax-sdk/x.h", "key.p8"):
            (self.root / "製品" / "b" / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / "製品" / "b" / name).touch()
        data = self.json("check", "--all", "製品", code=1)
        self.assertEqual(found(data), [("C06", "b/key.p8"), ("C06", "b/sdk/aax-sdk/x.h"), ("C04", "c/volund.toml")])
        self.assertEqual(data["summary"], "製品 3 個中 1 個合格")

    def test_all_with_a_copy(self) -> None:
        """フォルダごと写して作った製品は、番号が全部重なる。もとの 1 つだけを言う"""
        self.products(a=FREE, b=FREE, broken="[plugin]\n")
        data = self.json("check", "--all", "製品", code=1)
        self.assertEqual([s["code"] for s in data["skipped"]], ["C05"])  # 同じ理由は 1 つにまとめる
        clashes = [p["title"] for p in data["problems"] if p["code"] == "C04"]
        self.assertEqual(clashes, ["plugin.id が、a と同じ：com.example.first-blade", "plugin.name が、a と同じ：first blade"])
        self.assertEqual(data["summary"], "製品 3 個中 1 個合格")
        self.assertIn(("C01", "broken/volund.toml"), found(data))

    def test_all_with_a_copied_lock(self) -> None:
        """番号の記録だけを写すと、id が違っても番号が重なる"""
        self.products(a=EXAMPLE, b=SECOND)
        copied = "format = 1" + SPEC.split("```toml\nformat = 1")[1].split("```")[0]
        copied = re.sub(r"(?m)^plugin .*\n", "", copied)  # どの plugin.id の記録かが、書いていないもの
        for name in "ab":
            (self.root / "製品" / name / "volund.lock").write_text(copied, encoding="utf-8")
        data = self.json("check", "--all", "製品", code=1)
        self.assertEqual([p["title"].split(" ")[0] for p in data["problems"] if p["code"] == "C04"], ["vst3", "AU", "AAX"])

    def test_all_through_links(self) -> None:
        self.products(a=EXAMPLE)
        (self.root / "外").mkdir()
        (self.root / "外" / "volund.toml").write_text(SECOND, encoding="utf-8")
        (self.root / "製品" / "link").symlink_to(self.root / "外", target_is_directory=True)
        (self.root / "製品" / "loop").symlink_to(self.root / "製品", target_is_directory=True)
        self.assertEqual(self.json("check", "--all", "製品", code=0)["summary"], "製品 2 個中 2 個合格")

    def test_all_without_products(self) -> None:
        self.json("check", "--all", ".", code=2)
        self.json("check", "--all", "ない", code=2)
        self.json("check", "--all", ".", "--break", code=2)


class Break(Case):
    """--break は、端末の前の人だけ"""

    def setUp(self) -> None:
        super().setUp()
        self.write(FREE)
        self.json("check", code=0)
        self.edit("max     = 24.0", "max = 36.0")
        self.before = (self.root / lock.FILE).read_bytes()

    def test_without_a_terminal(self) -> None:
        data = self.json("check", "--break", code=5)
        self.assertIn("人が端末で", data["summary"])
        done = self.volund("check", "--break", "--quiet", say="First Blade\n")
        self.assertEqual((done.returncode, done.stdout), (5, ""))
        self.assertIn("人が端末で", done.stderr)
        self.assertEqual((self.root / lock.FILE).read_bytes(), self.before)

    def test_inspect_refuses(self) -> None:
        """forge と temper が呼ぶ形。言われないかぎり、壊す変更を認めない"""
        report = Report("forge")
        with self.assertRaises(Stop) as stop:
            check.inspect(self.root, report)
        self.assertEqual((stop.exception.code, [p["code"] for p in report.problems if p["severity"] == "error"]), (1, ["C03"]))
        self.assertEqual((self.root / lock.FILE).read_bytes(), self.before)

    @unittest.skipIf(sys.platform == "win32", "擬似端末がない")
    def test_half_a_terminal(self) -> None:
        """打ち込む側と、聞く文が出る側。片方だけが端末でも、人が見ているとは限らない"""
        import pty

        for stream in ("stdin", "stderr"):
            ours, theirs = pty.openpty()
            os.write(ours, b"First Blade\n")
            ends = {"stdin": subprocess.PIPE, "stderr": subprocess.PIPE} | {stream: theirs}
            command = [sys.executable, str(ROOT / "bin" / "volund"), "check", "--break"]
            child = subprocess.Popen(command, cwd=self.root, env=ENV, stdout=subprocess.PIPE, **ends)
            child.communicate(b"First Blade\n" if stream == "stderr" else None, timeout=20)
            os.close(ours)
            os.close(theirs)
            with self.subTest(stream):
                self.assertEqual(child.returncode, 5)
                self.assertEqual((self.root / lock.FILE).read_bytes(), self.before)

    def answer(self, *args: str, say: bytes | None, meanwhile: Callable = lambda: None) -> tuple[int, str, str]:
        """端末につないで動かし、聞かれたら say を打つ（None なら外から止める）。(終了コード, 端末に出た文, 標準出力)"""
        import pty

        ours, theirs = pty.openpty()
        command = [sys.executable, str(ROOT / "bin" / "volund"), "check", "--break", *args]
        child = subprocess.Popen(
            command, cwd=self.root, env=ENV, stdin=theirs, stderr=theirs, stdout=subprocess.PIPE, encoding="utf-8", start_new_session=True, preexec_fn=own_terminal
        )
        os.close(theirs)
        screen = b""
        sent = False
        try:
            while True:
                try:
                    more = os.read(ours, 4096)
                except OSError:  # Linux では、相手が閉じるとこうなる
                    break
                if not more:
                    break
                screen += more
                if not sent and "打ち込む：".encode() in screen:
                    meanwhile()
                    child.terminate() if say is None else os.write(ours, say)
                    sent = True
            out = child.communicate(timeout=20)[0]
        finally:
            child.kill()
            os.close(ours)
        return child.returncode, screen.decode(), out

    @unittest.skipIf(sys.platform == "win32", "擬似端末がない")
    def test_in_a_terminal(self) -> None:
        code, screen, _ = self.answer(say=b"First\n")
        self.assertEqual(code, 5)
        self.assertRegex(screen, "max = 36.0")
        self.assertEqual((self.root / lock.FILE).read_bytes(), self.before)

        code, screen, _ = self.answer(say=b"First Blade\n", meanwhile=lambda: self.edit("max = 36.0", "max = 48.0"))
        self.assertEqual((code, "聞いている間に設定が変わった" in screen), (5, True))  # 見せていない変更は認めない
        self.assertEqual((self.root / lock.FILE).read_bytes(), self.before)
        self.edit("max = 48.0", "max = 36.0")

        for way in (b"\x03", None):  # Ctrl+C と、外からの停止
            code, screen, out = self.answer("--json", say=way)
            self.assertEqual((code, re.findall("Traceback", screen)), (130, []))
            self.assertEqual(json.loads(out)["summary"], "途中で止めた")
            self.assertEqual((self.root / lock.FILE).read_bytes(), self.before)

        code, _, out = self.answer(say=b"First Blade\n")
        self.assertEqual((code, out), (0, "7 項目中 5 合格、0 不合格、2 未実施\n"))
        self.assertIn("max   = 36.0", (self.root / lock.FILE).read_text(encoding="utf-8"))
        self.json("check", code=0)

        code, screen, _ = self.answer(say=b"")  # 壊す変更がなければ、聞かずに通る
        self.assertEqual((code, "打ち込む" in screen), (0, False))
        self.edit('"0.1.0"', '"1"')
        code, screen, _ = self.answer(say=b"")  # 設定の誤りは、認めても通らない
        self.assertEqual((code, "打ち込む" in screen), (2, False))

    @unittest.skipIf(sys.platform == "win32", "擬似端末がない")
    def test_with_git(self) -> None:
        """認めたあとは、コミットするまで check が止める"""
        self.git("init", "-q")
        self.edit("max = 36.0", "max = 24.0")
        self.git("add", ".")
        self.git("commit", "-q", "-m", "test")
        self.edit("max = 24.0", "max = 36.0")
        self.json("check", code=1)
        code, screen, _ = self.answer(say=b"First Blade\n")
        self.assertEqual(code, 0)
        self.assertIn("volund.toml と一緒にコミットする", screen)
        (problem,) = (p for p in self.json("check", code=1)["problems"] if p["severity"] == "error")
        self.assertIn("認めたものなら、コミットする", problem["fix"])
        self.git("commit", "-q", "-a", "-m", "test")
        self.json("check", code=0)


if __name__ == "__main__":
    unittest.main()
