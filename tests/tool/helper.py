"""道具のテストで共通のもの。動かし方：python3 -m unittest discover -s tests/tool"""

from __future__ import annotations

import contextlib
import io
import json
import os
import signal
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tool"))

from volund import cli, project  # noqa: E402
from volund.report import Report, Stop, set_language  # noqa: E402

SPEC = (ROOT / "docs" / "spec.md").read_text(encoding="utf-8")
EXAMPLE = SPEC.split("```toml\n", 1)[1].split("```", 1)[0]  # 3.1 の volund.toml
SAMPLE = SPEC.split("```rust\n", 1)[1].split("```", 1)[0]  # 6.1 の src/lib.rs
JAPANESE = "[\u3040-\u30ff\u4e00-\u9fff\uff00-\uff60〜。、]"

# 自分の git の設定と、出力をためない設定（途中で切れたときの動きが変わる）は使わない
ENV = {name: value for name, value in os.environ.items() if not name.startswith("GIT_") and name != "PYTHONUNBUFFERED"} | {
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_SYSTEM": os.devnull,
    "GIT_AUTHOR_NAME": "Test",
    "GIT_AUTHOR_EMAIL": "test@example.com",
    "GIT_COMMITTER_NAME": "Test",
    "GIT_COMMITTER_EMAIL": "test@example.com",
}


def errors(report: Report) -> list[dict]:
    return [p for p in report.problems if p["severity"] == "error"]


class Case(unittest.TestCase):
    """日本語と空白の入ったフォルダに、製品を 1 つ置いて試す"""

    def setUp(self) -> None:
        set_language("ja")
        folder = tempfile.TemporaryDirectory(prefix="製品 の フォルダ ")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def write(self, text: str = EXAMPLE) -> None:
        (self.root / project.FILE).write_text(text, encoding="utf-8")

    def edit(self, old: str, new: str) -> None:
        text = (self.root / project.FILE).read_text(encoding="utf-8")
        self.assertIn(old, text)
        self.write(text.replace(old, new, 1))

    def load(self, text: str) -> tuple[project.Project | None, Report]:
        self.write(text)
        return self.read()

    def read(self) -> tuple[project.Project | None, Report]:
        report = Report("check")
        try:
            return project.load(self.root, report), report
        except Stop as stop:
            self.assertEqual(stop.code, 2)
            self.assertFalse(report.ok)
            return None, report

    def volund(self, *args: str, say: str = "") -> subprocess.CompletedProcess:
        command = [sys.executable, str(ROOT / "bin" / "volund"), *args]
        return subprocess.run(command, cwd=self.root, env=ENV, input=say, capture_output=True, encoding="utf-8", timeout=100)

    def inside(self, *args: str) -> tuple[int, str, str]:
        """別のプロセスにせず、この中で動かす。(終了コード, 標準出力, 標準エラー出力)"""
        out, err = io.StringIO(), io.StringIO()
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err), contextlib.chdir(self.root):
                return cli.main(list(args)), out.getvalue(), err.getvalue()
        finally:
            cli.on_stop(signal.default_int_handler)  # main は、終わるときに Ctrl+C を無視する形にする

    def json(self, *args: str, code: int) -> dict:
        """--json で動かす。標準出力が JSON だけであることも確かめる"""
        done = self.volund(*args, "--json")
        self.assertEqual(done.returncode, code, done.stdout + done.stderr)
        data = json.loads(done.stdout)
        self.assertEqual(data["ok"], code == 0)
        return data

    def git(self, *args: str) -> str:
        return subprocess.run(["git", *args], cwd=self.root, env=ENV, check=True, capture_output=True, encoding="utf-8").stdout
