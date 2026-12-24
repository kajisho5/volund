"""volund new（docs/spec.md 2 章）"""

import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from helper import SAMPLE, Case
from volund import forge, lock, new, project, rust
from volund.new import maker_code
from volund.report import Report

FILES = ".gitignore AGENTS.md CLAUDE.md Cargo.toml src/lib.rs tests/golden/.gitkeep tests/states/.gitkeep volund.toml".split()


class New(Case):
    def files(self, folder: str) -> list[str]:
        root = self.root / folder
        return sorted(p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file())

    def test_files(self) -> None:
        data = self.json("new", "first-blade", code=0)
        self.assertEqual(self.files("first-blade"), FILES)
        self.assertEqual(data["files"], {"root": "first-blade", "settings": "first-blade/volund.toml", "source": "first-blade/src/lib.rs"})
        self.assertEqual(self.json("check", "-C", "first-blade", code=0)["problems"], [])
        self.assertEqual([p.name for p in self.root.iterdir()], ["first-blade"])
        for name in FILES:
            self.assertNotRegex((self.root / "first-blade" / name).read_text(encoding="utf-8"), "@[A-Z]+@")
        self.assertEqual((self.root / "first-blade" / "src" / "lib.rs").read_text(encoding="utf-8"), SAMPLE)  # 仕様書の見本と同じ

    def test_rewrite(self) -> None:
        """番号の記録は、最初の check が作る。作ってすぐコミットしても、見本のつまみを自由に書き換えられる"""
        self.json("new", "first-blade", code=0)
        for words in (("init", "-q"), ("add", "."), ("commit", "-q", "-m", "test")):
            self.git(*words)
        settings = self.root / "first-blade" / project.FILE
        settings.write_text(settings.read_text(encoding="utf-8").replace("max     = 24.0", "max     = 36.0"), encoding="utf-8")
        self.git("commit", "-q", "-a", "-m", "test")
        (problem,) = self.json("check", "-C", "first-blade", code=1)["problems"]
        self.assertEqual((problem["code"], problem["where"]["file"]), ("C03", lock.FILE))  # 記録を、まだコミットしていない
        self.git("add", ".")
        self.git("commit", "-q", "-m", "test")
        self.assertEqual(self.json("check", "-C", "first-blade", code=0)["problems"], [])

    def test_short(self) -> None:
        """見本は短い（docs/design.md の G1。空行は除く）"""
        self.json("new", "first-blade", code=0)
        for name, limit in (("volund.toml", 50), ("src/lib.rs", 40)):
            text = (self.root / "first-blade" / name).read_text(encoding="utf-8")
            self.assertLessEqual(sum(bool(line.strip()) for line in text.splitlines()), limit)

    def test_compiles(self) -> None:
        """製品の名前が、Rust・標準ライブラリ・VOLUND・ひな形の使う名前でも、警告なしでコンパイルできる"""
        names = ["first-blade", "x", "a1", "shape", "std", "core", "test", "main", "lib", "self", "crate", "loop", "macro-rules"]
        names += [re.sub("(?<!^)(?=[A-Z])", "-", name).lower() for name in rust.TAKEN]
        with tempfile.TemporaryDirectory() as work:
            env = os.environ | {"CARGO_TERM_COLOR": "never", "CARGO_TARGET_DIR": work}
            for name in names:
                with self.subTest(name):
                    self.json("new", name, code=0)
                    report = Report("check")
                    product = project.load(self.root / name, report)
                    forge._prepare(product, lock.update(product, report))
                    done = subprocess.run(["cargo", "check", "--quiet"], cwd=self.root / name, env=env, capture_output=True, encoding="utf-8")
                    self.assertEqual((done.returncode, done.stderr), (0, ""))

    def test_does_not_overwrite(self) -> None:
        (self.root / "empty").mkdir()
        self.json("new", "empty", code=0)
        before = {name: (self.root / "empty" / name).read_bytes() for name in self.files("empty")}
        data = self.json("new", "empty", code=2)
        self.assertIn("空ではない", data["problems"][0]["title"])
        self.assertEqual({name: (self.root / "empty" / name).read_bytes() for name in self.files("empty")}, before)
        (self.root / "file").touch()
        self.json("new", "file", code=2)

    def test_cannot_write(self) -> None:
        for place in ((new.tempfile, "TemporaryDirectory"), (new.Path, "touch")):  # 始めと、途中
            with self.subTest(place), mock.patch.object(*place, side_effect=PermissionError(13, "Permission denied")):
                code, out, _ = self.inside("new", "first-blade", "--json")
            self.assertEqual((code, json.loads(out)["problems"][0]["title"]), (2, "first-blade を作れない"))
            self.assertEqual(list(self.root.iterdir()), [])
        (self.root / "locked").mkdir()
        with mock.patch.object(new.Path, "iterdir", side_effect=PermissionError(13, "Permission denied")):  # 中を見られないフォルダ
            code, out, _ = self.inside("new", "locked", "--json")
        self.assertEqual((code, json.loads(out)["problems"][0]["code"]), (2, "usage"))

    def test_two_at_once(self) -> None:
        """同じ名前で同時に作っても、できるのは 1 つで、中身がそろっている"""
        touch = Path.touch

        def other_first(*args, **more):
            if not (self.root / "first-blade").exists():
                self.json("new", "first-blade", code=0)
                self.json("check", "--all", ".", code=0)  # 作りかけのものは、製品に数えない
            return touch(*args, **more)

        with mock.patch.object(new.Path, "touch", other_first):
            code, _, err = self.inside("new", "first-blade")
        self.assertEqual((code, "作れない" in err), (2, True))
        self.assertEqual([p.name for p in self.root.iterdir()], ["first-blade"])
        self.assertEqual(self.files("first-blade"), sorted([*FILES, lock.FILE]))  # check が作った記録も残る

    def test_names(self) -> None:
        for name, better in {
            "First Blade": "first-blade",
            "FirstBlade": "first-blade",
            "first_blade": "first-blade",
            "ひな形": "first-blade",
            "../x": "x",
            "con": "con-effect",
            "build": "build-effect",
            "volund": "volund-effect",
            "": "first-blade",
            "a" * 65: "first-blade",
        }.items():
            with self.subTest(name):
                (problem,) = self.json("new", name, code=2)["problems"]
                self.assertTrue(problem["fix"].startswith(better + " "), problem)
        self.assertEqual(list(self.root.iterdir()), [])
        self.json("new", "a" * 64, code=0)

    def test_id_and_maker(self) -> None:
        self.json("new", "eq", "--id", "com.example.my-eq", "--maker", '"音" \\ Lab', code=0)
        product = project.load(self.root / "eq", Report("check"))
        self.assertEqual((product.id, product.maker_name), ("com.example.my-eq", '"音" \\ Lab'))
        self.assertIn('"\\"音\\" \\\\ Lab"', (self.root / "eq" / project.FILE).read_text(encoding="utf-8"))  # \\u の形にしない
        for option, value in (("--id", "eq"), ("--id", "com.Example.eq"), ("--maker", ""), ("--maker", "a\nb"), ("--maker", "長" * 65), ("--maker", "a\udcff")):
            with self.subTest(value):
                (problem,) = self.json("new", "other", option, value, code=2)["problems"]
                self.assertIn(option, problem["title"])
        self.assertEqual([p.name for p in self.root.iterdir()], ["eq"])
        self.json("new", "wide", "--maker", "音の　会社", code=0)

    def test_maker_code(self) -> None:
        for name in ("Example Audio", "音の会社", "X", "3D Lab", "aeiou", "é"):
            self.assertTrue(project.MAKER["code"].test(maker_code(name)), name)
        self.assertEqual(maker_code("Example Audio"), "Exmp")


if __name__ == "__main__":
    unittest.main()
