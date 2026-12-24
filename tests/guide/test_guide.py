"""AI 用の説明書（docs/ai.md）が、今の道具と合っているか（docs/spec.md 17.1）

載せた例と examples/ の見本を、説明書の手順のとおりに作って検査する。今は Linux だけ
動かし方：python3 -m unittest discover -s tests/guide
公式の検査（F01・F02）は、道具が PATH か環境変数（VOLUND_CLAP_VALIDATOR・VOLUND_VST3_VALIDATOR）で見つかるときだけ試す
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

VOLUND = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(VOLUND / "tool"))

from volund import cli, project, temper  # noqa: E402

GUIDE = (VOLUND / "docs" / "ai.md").read_text(encoding="utf-8")
CHAPTERS = re.split(r"(?m)^## \d\. ", GUIDE)  # 0 は前書き


def ticked(chapter: int) -> set[str]:
    """章の中の、` で囲んだ言葉"""
    return set(re.findall(r"`([^`\n]+)`", re.sub(r"(?ms)^```.*?^```", "", CHAPTERS[chapter])))


def missing(code: str) -> bool:
    """公式の検査の道具がないか"""
    name = temper.VALIDATORS[code]
    return shutil.which(os.environ.get(f"VOLUND_{temper.NAMES[name]}_VALIDATOR", f"{name}-validator")) is None


class Words(unittest.TestCase):
    """書いてあることが、道具の持っている一覧と同じか"""

    def test_length(self) -> None:
        self.assertLessEqual(len(GUIDE.splitlines()), 300)
        self.assertEqual(len(CHAPTERS), 9)

    def test_settings(self) -> None:
        """使える項目は 2 章に、まだ使えない項目は 8 章に、全部ある"""
        usable, later = ticked(2), ticked(8)
        for table, rules in project.TABLES.items():
            for key in rules:
                name = f"{table}.{key}"
                with self.subTest(name):
                    if table in project.NOT_YET or name in project.NOT_YET:
                        self.assertTrue({name, f"[{table}]"} & later)
                    elif name != "ai.connect":
                        self.assertIn(name, usable)
        for key in project.PARAM:
            with self.subTest(key):
                self.assertIn(f"param.{key}" if f"param.{key}" in project.NOT_YET else key, later | usable)
        for name in ("readout", "action", "sign", "ship", "license"):
            self.assertIn(f"[[{name}]]" if name in ("readout", "action") else f"[{name}]", later)

    def test_features(self) -> None:
        listed = re.findall(r"`([^`]+)`", re.search(r"(?m)次から 1 つ以上：(.+)$", CHAPTERS[2])[1])
        self.assertEqual([f for f in project.FEATURES if f not in ("audio-effect", "mono", "stereo")], listed)  # この 3 つは、道具が足す

    def test_commands(self) -> None:
        made = {name for name in cli.COMMANDS if (VOLUND / "tool" / "volund" / f"{name}.py").exists()}
        first = " ".join(ticked(1)) + CHAPTERS[1].split("```")[1]
        for name in made:
            self.assertRegex(first, rf"\b{name}\b")
        self.assertEqual({name for name in cli.COMMANDS if name in ticked(8)}, cli.COMMANDS.keys() - made)

    def test_checks(self) -> None:
        later = CHAPTERS[8].split("検査の ")[1].split("。")[0]
        found = {f"{a[0]}{n:02}" for a, b in re.findall(r"([A-Z]\d\d)(?:〜[A-Z](\d\d))?", later) for n in range(int(a[1:]), int(b or a[1:]) + 1)}
        found |= {code for kind in re.findall(r"([A-Z]) の全部", later) for code in temper.CODES if code[0] == kind}
        self.assertEqual(found, set(temper.NOT_YET))
        named = set(re.findall(r"\b[A-Z]\d\d\b", CHAPTERS[6]))
        self.assertLessEqual(named, set(temper.CODES) - found)

    def test_exit_codes(self) -> None:
        line = next(line for line in CHAPTERS[1].splitlines() if line.startswith("- 終了コード："))
        table = (VOLUND / "docs" / "spec.md").read_text(encoding="utf-8").split("\n## 13. ")[1].split("\n## 14. ")[0]
        self.assertEqual(re.findall(r"\b\d+\b", line), re.findall(r"(?m)^\| (\d+) \|", table))


@unittest.skipIf(sys.platform != "linux", "製品のビルドは、まだ Linux だけ")
class Builds(unittest.TestCase):
    """載せたものを、1 章の手順で作る"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.enterClassContext(mock.patch.dict(os.environ, {"CMAKE_BUILD_PARALLEL_LEVEL": os.environ.get("CMAKE_BUILD_PARALLEL_LEVEL", "2")}))
        cls.root = Path(cls.enterClassContext(tempfile.TemporaryDirectory(prefix="説明書 の 例 ")))
        cls.enterClassContext(mock.patch.dict(os.environ, {"VOLUND_CACHE": str(cls.root / "cache")}))

    def volund(self, folder: Path, *words: str) -> dict:
        command = [sys.executable, VOLUND / "bin" / "volund", "-C", folder, *words, "--json"]
        done = subprocess.run(command, capture_output=True, encoding="utf-8")
        self.assertEqual((done.returncode, done.stderr), (0, ""), done.stdout)
        data = json.loads(done.stdout)
        self.assertEqual((data["problems"], data["relaxed"]), ([], []))
        return data

    def make(self, folder: Path, *words: str) -> None:
        for step in ("check", "forge"):
            self.volund(folder, step)
        skipped = {s["code"] for s in self.volund(folder, "temper", *words)["skipped"]}
        allowed = {*temper.NOT_YET, "C04", "C05"} | {code for code in temper.VALIDATORS if missing(code)}
        self.assertLessEqual(skipped, allowed)

    def test_example(self) -> None:
        settings, source = (re.findall(rf"(?ms)^```{kind}\n(.*?)^```", CHAPTERS[5]) for kind in ("toml", "rust"))
        self.assertEqual((len(settings), len(source)), (1, 1))
        slug = re.search(r"volund new (\S+)", CHAPTERS[1])[1]
        self.volund(self.root, "new", slug)
        folder = self.root / slug
        (file,) = (folder / "src").iterdir()
        self.assertIn(f"src/{file.name}", CHAPTERS[1])
        self.assertIn(re.search(r'(?m)^id +=.*$', (folder / "volund.toml").read_text(encoding="utf-8"))[0], settings[0])
        (folder / "volund.toml").write_text(settings[0], encoding="utf-8")
        file.write_text(source[0], encoding="utf-8")
        self.make(folder)

    def test_examples(self) -> None:
        for example in (VOLUND / "examples").iterdir():
            with self.subTest(example.name):
                folder = shutil.copytree(example, self.root / f"{example.name} の写し", ignore=shutil.ignore_patterns("build"))
                self.make(folder, "--quick")
                self.assertEqual((folder / "volund.lock").read_bytes(), (example / "volund.lock").read_bytes())  # 番号の記録が古くない


if __name__ == "__main__":
    unittest.main()
