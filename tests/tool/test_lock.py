"""番号の記録（docs/spec.md 4 章）"""

import re
import subprocess
import tomllib
import unittest
from pathlib import Path
from unittest import mock

from helper import ENV, EXAMPLE, SPEC, Case, errors
from volund import lock
from volund.report import Stop

PAN = '[[param]]\nid = "pan"\nname = "Pan"\nhelp = "左右"\nmin = -1\nmax = 1\ndefault = 0\n'
TONE = EXAMPLE[EXAMPLE.index('[[param]]\nid      = "tone"') : EXAMPLE.index('[[param]]\nid      = "shape"')]


class Lock(Case):
    def update(self, text: str = "", *, force: bool = False):
        product, report = self.load(text) if text else self.read()
        self.assertIsNotNone(product, report.lines())
        try:
            return lock.update(product, report, force=force), report
        except Stop as stop:
            self.assertEqual(stop.code, 1)
            return None, report

    def commit(self) -> None:
        """git の中のテスト（WithGit）では、ここでコミットする"""

    def numbers(self, text: str) -> dict[str, int]:
        made, report = self.update(text)
        self.assertEqual([p for p in report.problems if p["code"] == "C03"], [])  # 注意も出ない
        self.commit()
        return made.numbers

    def refused(self, text: str = "") -> dict:
        """C03 になり、volund.lock が変わらない"""
        before = (self.root / lock.FILE).read_bytes()
        _, report = self.update(text)
        (problem,) = errors(report)
        self.assertEqual(problem["code"], "C03")
        self.assertEqual((self.root / lock.FILE).read_bytes(), before)
        return problem

    def test_numbers_never_move(self) -> None:
        first = self.numbers(EXAMPLE)
        self.assertEqual(first, {"volund.bypass": 1, "volund.mix": 2, "volund.output": 3, "drive": 4, "tone": 5, "shape": 6})
        before = (self.root / lock.FILE).read_bytes()

        added = EXAMPLE.replace("mix    = true", "mix = true\ndelta = true").replace('[[param]]\nid      = "drive"', PAN + '[[param]]\nid      = "drive"')
        self.assertEqual(self.numbers(added), first | {"volund.delta": 7, "pan": 8})

        moved = EXAMPLE.replace(TONE, "").replace("[[page]]", TONE + "[[page]]")
        self.assertEqual(self.numbers(moved), first)

        page = 'params = ["drive", "tone"', 'params = ["drive"'
        self.assertNotIn("tone", self.numbers(EXAMPLE.replace(TONE, "").replace(*page)))
        entries = {p["id"]: p for p in tomllib.loads((self.root / lock.FILE).read_text(encoding="utf-8"))["param"]}
        self.assertTrue(entries["tone"]["retired"] and entries["pan"]["retired"])

        self.assertEqual(self.numbers(EXAMPLE), first)
        self.assertEqual(self.numbers(EXAMPLE.replace("[[page]]", PAN.replace('"pan"', '"width"') + "[[page]]"))["width"], 9)
        self.assertNotEqual((self.root / lock.FILE).read_bytes(), before)

    def test_second_run_writes_nothing(self) -> None:
        self.numbers(EXAMPLE)
        path = self.root / lock.FILE
        for content in (path.read_bytes(), path.read_bytes().replace(b"\n", b"\r\n")):  # Windows の git は、取り出すときに改行を変える
            path.write_bytes(content)
            before = path.stat().st_mtime_ns
            self.numbers(EXAMPLE)
            self.assertEqual(path.stat().st_mtime_ns, before)
        self.assertEqual({p.name for p in self.root.iterdir()} - {".git"}, {"volund.lock", "volund.toml"})  # 一時ファイルが残らない

    def test_ids_depend_only_on_plugin_id(self) -> None:
        """式を変えると、出した製品の番号が変わる。ここの値は変えてはいけない"""
        made, _ = self.update(EXAMPLE.replace("First Blade", "Another").replace("Exmp", "Othr"))
        self.assertEqual((made.vst3, made.au_type, made.au_subtype, made.aax_product), ("cd507416f60c5c9aa331e47f59419a98", "aufx", "McAJ", "McAJ"))
        self.assertEqual(made.aax_native, {"mono": "Wzs3", "stereo": "P4qo"})

    def test_codes(self) -> None:
        codes = [lock.code(f"com.example.p{i}") for i in range(2000)]
        for code in codes:
            self.assertRegex(code, r"\A[A-Z][A-Za-z0-9]{3}\Z")
        self.assertGreater(len(set(codes)), 1995)
        # 計算すると、モノとステレオが同じになる id（1,800 万個の中に 2 つあった）
        self.assertEqual(lock.product_ids("com.example.p2941925")["aax_native"], {"mono": "WHQk", "stereo": "Iis4"})

    def test_changes_of_meaning(self) -> None:
        self.numbers(EXAMPLE)
        for old, new, found in (
            ("max     = 24.0", "max = 36.0", "max = 36.0"),
            ("min     = 0.0", "min = -6", "min = -6.0"),
            ('curve   = "log"', "", 'curve = "lin"'),
            ("default = 6.0", 'default = 6.0\ncurve = "skew"\nk = 2', 'curve = "skew", k = 2.0'),
            ('["Soft", "Hard"]', '["Hard", "Soft"]', "Soft が 2 番目"),
            ('["Soft", "Hard"]', '["Soft", "Middle", "Hard"]', "Hard が 3 番目"),
            ('steps   = ["Soft", "Hard"]\ndefault = "Soft"', "min = 0\nmax = 1\ndefault = 0", 'kind = "range"'),
        ):
            with self.subTest(new):
                text = EXAMPLE.replace(old, new, 1)
                problem = self.refused(text)
                self.assertIn(found, problem["found"])
                self.assertRegex(text.split("\n")[problem["where"]["line"] - 1], "^id ")
                self.assertIn("人が volund check --break を実行する", problem["fix"])
                self.assertEqual("volund.lock を消して" in problem["fix"], type(self) is Lock)  # git の外でだけ勧める
        self.assertEqual(self.refused(EXAMPLE.replace('["Soft", "Hard"]', '["Hard", "Soft"]'))["expected"], "Soft が 1 番目")

    def test_steps_may_grow_and_be_renamed(self) -> None:
        self.numbers(EXAMPLE)
        self.numbers(EXAMPLE.replace('["Soft", "Hard"]', '["Smooth", "Hard", "Fold"]').replace('default = "Soft"', 'default = "Smooth"'))
        self.assertIn("count", self.refused(EXAMPLE)["found"])  # 減らすのはだめ

    def test_returning_param_keeps_its_meaning(self) -> None:
        self.numbers(EXAMPLE.replace("[[page]]", PAN + "[[page]]"))
        self.numbers(EXAMPLE)
        self.refused(EXAMPLE.replace("[[page]]", PAN.replace("max = 1", "max = 2") + "[[page]]"))

    def test_other_product(self) -> None:
        self.numbers(EXAMPLE)
        problem = self.refused(EXAMPLE.replace("com.example.first-blade", "com.example.second-blade"))
        self.assertEqual((problem["found"], problem["expected"]), ("com.example.second-blade", "com.example.first-blade"))
        self.assertIn("人が volund check --break を実行する", problem["fix"])

    def test_other_maker(self) -> None:
        """AU と AAX は、作者のコードと製品のコードの組で見分ける"""
        self.numbers(EXAMPLE)
        text = EXAMPLE.replace('"Exmp"', '"Othr"')
        self.assertNotEqual(text, EXAMPLE)
        problem = self.refused(text)
        self.assertEqual((problem["where"]["file"], problem["found"], problem["expected"]), ("volund.toml", "Othr", "Exmp"))
        _, report = self.update(text, force=True)
        self.assertEqual([p["severity"] for p in report.problems if p["code"] == "C03"], ["warning"])
        self.commit()
        self.numbers(text)

    def test_spec_example(self) -> None:
        """4 章の例（段階の名前と plugin がない、前の形）も読める。番号と ID は、書いてあるものを使う"""
        text = next(part for part in SPEC.split("```toml\n") if part.startswith("format = 1")).split("```", 1)[0]
        (self.root / lock.FILE).write_text(text, encoding="utf-8")
        made, report = self.update(EXAMPLE)
        self.assertEqual(errors(report), [])
        self.assertEqual((made.vst3, made.au_subtype, made.aax_native["stereo"]), ("8f1c2ad09b7e4c55a3d0e6b1f4720c9e", "FiBl", "FiB2"))
        self.assertEqual(made.numbers, {"volund.bypass": 1, "drive": 4, "volund.mix": 5, "volund.output": 6, "tone": 7, "shape": 8})

    def test_broken_file(self) -> None:
        self.numbers(EXAMPLE)
        good = (self.root / lock.FILE).read_text(encoding="utf-8")
        for name, text, line in (  # line は、指すはずの行に入っている文字
            ("書き方", good.replace("n     = 4", "n = "), "n = "),
            ("衝突", good.replace("n     = 6", "<<<<<<< HEAD\nn     = 6\n=======\nn = 7\n>>>>>>> other"), "<<<<<<<"),
            ("同じ番号", good.replace("n     = 6", "n     = 5"), "n     = 5"),
            ("同じ id", good.replace('id    = "shape"', 'id    = "tone"'), "n     = 6"),
            ("0 番", good.replace("n     = 4", "n     = 0"), "n     = 0"),
            ("大きすぎる番号", good.replace("n     = 6", f"n     = {2**31}"), str(2**31)),
            ("番号がない", good.replace("n     = 4\n", ""), "[[param]]"),
            ("id がない", good.replace('id    = "drive"\n', ""), "[[param]]"),
            ("種類がない", good.replace('kind  = "range"\n', "", 1), "[[param]]"),
            ("数でない範囲", good.replace("max   = 24.0", 'max   = "24"', 1), 'max   = "24"'),
            ("新しい形式", good.replace("format = 1", "format = 2"), "format = 2"),
            ("範囲がない", good.replace("max   = 24.0\ncurve", "curve", 1), "[[param]]"),
            ("短い ID", re.sub('vst3 .*', 'vst3 = "12"', good), "vst3"),
            ("空", "", None),
        ):
            with self.subTest(name):
                self.assertNotEqual(text, good)
                (self.root / lock.FILE).write_text(text, encoding="utf-8")
                made, report = self.update()
                self.assertIsNone(made)
                (problem,) = errors(report)
                self.assertEqual(problem["code"], "C03")
                self.assertIn("fix", problem)
                if line is None:
                    self.assertNotIn("found", problem)
                else:
                    self.assertIn(line, text.split("\n")[problem["where"]["line"] - 1])
                self.assertEqual((self.root / lock.FILE).read_text(encoding="utf-8"), text)

    def test_missing_ids_are_filled(self) -> None:
        self.numbers(EXAMPLE)
        good = (self.root / lock.FILE).read_text(encoding="utf-8")
        for line in re.findall(r'^\w+ += "\w+"\n', good.split("[[param]]")[0], re.M) + [good[good.index("[ids]") : good.index("[[param]]")]]:
            (self.root / lock.FILE).write_text(good.replace(line, "", 1), encoding="utf-8")
            _, report = self.update(EXAMPLE)
            self.assertEqual((errors(report), (self.root / lock.FILE).read_text(encoding="utf-8")), ([], good))

    def test_newer_format(self) -> None:
        self.write()
        (self.root / lock.FILE).write_text("format = 2\n", encoding="utf-8")
        self.assertIn("volund を新しいバージョンにする", self.refused()["fix"])

    def test_linked_file(self) -> None:
        """リンクなら、リンクを残して、指す先を書く"""
        (self.root / "記録").mkdir()
        (self.root / lock.FILE).symlink_to(Path("記録") / "a.lock")
        self.update(EXAMPLE)
        self.assertTrue((self.root / lock.FILE).is_symlink())
        self.assertEqual([p.name for p in (self.root / "記録").iterdir()], ["a.lock"])

    def test_unreadable_and_unwritable(self) -> None:
        (self.root / lock.FILE).mkdir()
        made, report = self.update(EXAMPLE)
        self.assertEqual((made, [(p["code"], p["title"]) for p in errors(report)]), (None, [("C03", "volund.lock を読めない")]))
        (self.root / lock.FILE).rmdir()
        with mock.patch.object(lock.os, "replace", side_effect=PermissionError(13, "Permission denied")):  # Windows で、ほかのアプリが開いているとき
            made, report = self.update(EXAMPLE)
        self.assertEqual((made, [(p["code"], p["title"]) for p in errors(report)]), (None, [("C03", "volund.lock を書けない")]))
        self.assertEqual([p.name for p in self.root.glob("volund.*")], ["volund.toml"])

    def test_force(self) -> None:
        self.numbers(EXAMPLE)
        text = EXAMPLE.replace("max     = 24.0", "max = 36.0").replace("com.example.first-blade", "com.example.second-blade")
        made, report = self.update(text, force=True)
        self.assertEqual([p["severity"] for p in report.problems if p["code"] == "C03"], ["warning", "warning"])
        self.assertEqual(made.vst3, lock.product_ids("com.example.second-blade")["vst3"])
        self.commit()
        self.assertEqual(self.numbers(text), {"volund.bypass": 1, "volund.mix": 2, "volund.output": 3, "drive": 4, "tone": 5, "shape": 6})


class WithGit(Lock):
    """git の中では、コミットした記録を守る"""

    def setUp(self) -> None:
        super().setUp()
        self.git("init", "-q")

    def commit(self) -> None:
        self.git("add", ".")
        self.git("commit", "-q", "--allow-empty", "-m", "test")

    def test_free_before_the_first_commit(self) -> None:
        self.update(EXAMPLE)
        text = EXAMPLE.replace("max     = 24.0", "max = 36.0").replace("com.example.first-blade", "com.example.second-blade").replace("Exmp", "Othr")
        made, report = self.update(text)
        self.assertEqual(errors(report), [])
        self.assertEqual((made.numbers["drive"], made.vst3), (4, lock.product_ids("com.example.second-blade")["vst3"]))

    def test_free_for_a_new_param(self) -> None:
        self.numbers(EXAMPLE)
        self.update(EXAMPLE.replace("[[page]]", PAN + "[[page]]"))
        _, report = self.update(EXAMPLE.replace("[[page]]", PAN.replace("max = 1", "max = 2") + "[[page]]"))
        self.assertEqual(errors(report), [])

    def test_deleted_file_comes_back(self) -> None:
        self.numbers(EXAMPLE)
        before = (self.root / lock.FILE).read_bytes()
        (self.root / lock.FILE).unlink()
        self.update(EXAMPLE)
        self.assertEqual((self.root / lock.FILE).read_bytes(), before)

    def test_edited_file(self) -> None:
        """記録を手で直しても、番号はコミットしてあるものに戻る"""
        first = self.numbers(EXAMPLE)
        path = self.root / lock.FILE
        good = path.read_text(encoding="utf-8")
        for text in (
            good.replace("n     = 6", "n     = 9"),
            good[: good.rindex("[[param]]")],
            good.replace('"cd507416f60c5c9aa331e47f59419a98"', '"' + "0" * 32 + '"'),
            good.replace('mono   = "Wzs3"', 'mono   = "Mono"'),
            good.replace('"Exmp"', '"Othr"'),
        ):
            self.assertNotEqual(text, good)
            path.write_text(text, encoding="utf-8")
            made, report = self.update()
            self.assertEqual(made.numbers, first)
            (title,) = [p["title"] for p in report.problems if p["code"] == "C03"]
            self.assertIn("コミットしてある番号に戻した", title)
            self.assertEqual(path.read_text(encoding="utf-8"), good)

    def test_edited_to_match(self) -> None:
        """記録のほうを volund.toml に合わせて直しても、通らない"""
        self.numbers(EXAMPLE)
        path = self.root / lock.FILE
        good = path.read_text(encoding="utf-8")
        path.write_text(good.replace("min   = 0.0\nmax   = 24.0", "min   = 0.0\nmax   = 36.0"), encoding="utf-8")
        problem = self.refused(EXAMPLE.replace("max     = 24.0", "max = 36.0"))
        self.assertEqual((problem["found"], problem["expected"]), ("max = 36.0", "max = 24.0"))
        self.assertIn("人が volund check --break で認めたものなら、コミットする", problem["fix"])

        for before, after in (("com.example.first-blade", "com.example.second-blade"), ("Exmp", "Othr")):
            path.write_text(good.replace(before, after), encoding="utf-8")
            problem = self.refused(EXAMPLE.replace(before, after))
            self.assertEqual(problem["expected"], before)
            self.assertIn("認めたものなら、コミットする", problem["fix"])

    def test_number_taken_by_the_commit(self) -> None:
        """取り込んだコミットと、手元のまだコミットしていない番号がぶつかったら、手元のほうを振り直す"""
        self.numbers(EXAMPLE)
        self.update(EXAMPLE.replace("[[page]]", PAN + "[[page]]"))
        mine = (self.root / lock.FILE).read_text(encoding="utf-8")
        width = PAN.replace('"pan"', '"width"')
        self.git("checkout", "-q", ".")
        self.numbers(EXAMPLE.replace("[ui]", width + "[ui]"))
        (self.root / lock.FILE).write_text(mine, encoding="utf-8")
        made, report = self.update(EXAMPLE.replace("[[page]]", PAN + "[[page]]").replace("[ui]", width + "[ui]"))
        self.assertEqual((errors(report), made.numbers["width"], made.numbers["pan"]), ([], 7, 8))

    def test_broken_commit(self) -> None:
        """壊れた記録をコミットしていたら、手元の記録のほうを守る"""
        self.numbers(EXAMPLE)
        good = (self.root / lock.FILE).read_bytes()
        (self.root / lock.FILE).write_bytes(b"<<<<<<< HEAD\n")
        self.commit()
        (self.root / lock.FILE).write_bytes(good)
        self.refused(EXAMPLE.replace("max     = 24.0", "max = 36.0"))

    def test_merge(self) -> None:
        """2 つのブランチが別のパラメータを足しても、案内のとおりにすれば、公開した main の番号は動かない"""
        width = PAN.replace('"pan"', '"width"')
        both = EXAMPLE.replace("[[page]]", PAN + "[[page]]").replace("[ui]", width + "[ui]")
        self.numbers(EXAMPLE)
        self.git("branch", "-M", "main")
        self.git("checkout", "-q", "-b", "other")
        self.numbers(EXAMPLE.replace("[[page]]", PAN + "[[page]]"))
        self.git("checkout", "-q", "main")
        self.numbers(EXAMPLE.replace("[ui]", width + "[ui]"))
        for here, incoming, side in (("main", "other", "--ours"), ("other", "main", "--theirs")):
            with self.subTest(here):
                self.git("checkout", "-q", "-f", here)
                merged = subprocess.run(["git", "merge", "-q", incoming], cwd=self.root, env=ENV, capture_output=True)
                self.assertNotEqual(merged.returncode, 0)
                _, report = self.update(both)
                self.assertIn(side, errors(report)[0]["fix"])
                self.git("checkout", side, "volund.lock")
                for _ in range(2):  # コミットする前に、何度動かしても同じ
                    made, report = self.update()
                    self.assertEqual([p for p in report.problems if p["code"] == "C03"], [])
                    self.assertEqual((made.numbers["width"], made.numbers["pan"]), (7, 8))
                self.git("merge", "--abort")


if __name__ == "__main__":
    unittest.main()
