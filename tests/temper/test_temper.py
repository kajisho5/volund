"""volund temper のテスト。わざと壊した見本が狙った番号で落ち、正しい見本が全部通るか。今は Linux だけ

動かし方：python3 -m unittest discover -s tests/temper
F01 と F02 は、公式の検査道具が PATH か環境変数（VOLUND_CLAP_VALIDATOR・VOLUND_VST3_VALIDATOR）で見つかるときだけ試す
"""

from __future__ import annotations

import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
VOLUND = HERE.parents[1]
sys.path.insert(0, str(VOLUND / "tool"))

from volund import check, gen, temper  # noqa: E402
from volund.report import Report  # noqa: E402

# products/ の見本 → 落ちるはずの番号。ほかの番号は、全部通らなければならない
BROKEN = {
    "allocates": "R01",
    "block_length": "S01 S08 S16",
    "bounce": "S10",
    "latency": "S03",
    "latency_setting": "S03",
    "leaks": "R05",
    "memory": "S16 S17 S18",
    "mono": "S12",
    "no_sound": "S03",
    "rate_change": "S09",
    "reset": "S05 S16 S18",
    "sidechain": "S12",
    "silence_cost": "S07",
    "tail": "S04",
    "tempo_cost": "S11",
    "too_loud": "P01",
}
BROKEN_CLAP = {  # CLAP だけ：枠が壊れた値を無音にしたことを、VST3 はホストに知らせられない。raw は CLAP を直接書いた見本
    "never_recovers": "S06",
    "nan_at_the_end": "P01",
    "raw_stays_nan": "S06",
    "raw_long_block": "S08",
    "raw_early_bypass": "S13",
    "raw_lost_value": "P02",
    "raw_unchecked_state": "P03",
    "raw_rough_text": "P06",
    "raw_crashes": "S11",
}

REPLAY = {"S16", "S17", "S18"}  # VOLUND で作っていないプラグインと、つまみを自分で動かす製品では、見られない

SETTINGS = """
[plugin]
id = "com.example.temper"
name = "Temper Test"
version = "0.1.0"
summary = "test"
features = ["utility"]

[maker]
name = "Example Audio"
code = "Exmp"

[frame]
mix = true
output = true

[[param]]
id = "drive"
name = "Drive"
help = "音量を変える"
min = -12.0
max = 12.0
default = 0.0
unit = "dB"

[[param]]
id = "size"
name = "Size"
help = "先読みの長さを変える"
min = 1.0
max = 20.0
default = 10.0
unit = "ms"
curve = "log"
restart = true

[[param]]
id = "shape"
name = "Shape"
help = "丸め方を選ぶ"
steps = ["Soft", "Hard"]
default = "Soft"
"""


SIDECHAIN = ("good", "same_number", "sidechain")  # 2 つ目の入力のある見本


def make(name: str) -> None:
    """products/<name>.rs を、forge が扱うのと同じ形の製品にする"""
    root = BASE / "products" / name
    (root / "src").mkdir(parents=True)
    source = "good" if name == "same_number" else name  # 同じ中身で、2 つのつまみの番号が同じ
    shutil.copy(HERE / "products" / f"{source}.rs", root / "src" / "lib.rs")
    shutil.copy(HERE / "products" / "delay.rs", root / "src")
    settings = SETTINGS
    if name in SIDECHAIN:
        settings += "\n[audio]\nsidechain = true\n"
    if name == "bare":  # つまみは Bypass だけ
        settings = settings.partition("[frame]")[0]
    (root / "volund.toml").write_text(settings, encoding="utf-8")
    code = gen.code(*check.inspect(root, Report("check")))
    if name == "same_number":  # volund check が断るので、できたコードのほうを壊す
        assert code.count("n: 5,") == 1
        code = code.replace("n: 5,", "n: 4,")
    (root / "build").mkdir()
    (root / "build" / "volund.rs").write_text(code, encoding="utf-8")
    package = f'[package]\nname = "{name}"\nedition = "2024"\n\n[lib]\ncrate-type = ["cdylib"]\n\n[dependencies]\nvolund = {{ path = {json.dumps(str(VOLUND))} }}\n'
    (root / "Cargo.toml").write_text(package, encoding="utf-8")


def place(name: str) -> None:
    """できたものを、<name>.clap と <name>.vst3 として置く"""
    made = BASE / "cargo" / "release" / f"lib{name}.so"
    os.link(made, BASE / f"{name}.clap")
    inside = BASE / f"{name}.vst3" / "Contents" / f"{platform.machine()}-linux" / f"{name}.so"
    inside.parent.mkdir(parents=True)
    os.link(made, inside)


def build(command: list) -> None:
    done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8")
    if done.returncode != 0:
        raise RuntimeError(done.stdout)


def setUpModule() -> None:
    global BASE
    if sys.platform != "linux":
        raise unittest.SkipTest("見本のビルドは、まだ Linux だけ")
    holder = tempfile.TemporaryDirectory(prefix="検査 の テスト ")
    unittest.addModuleCleanup(holder.cleanup)
    BASE = Path(holder.name)
    settings = {"VOLUND_CACHE": str(BASE / "cache"), "CMAKE_BUILD_PARALLEL_LEVEL": os.environ.get("CMAKE_BUILD_PARALLEL_LEVEL", "2")}
    unittest.enterModuleContext(mock.patch.dict(os.environ, settings))

    names = ["same_number", *sorted(path.stem for path in (HERE / "products").glob("*.rs") if path.stem != "delay")]
    for name in names:
        make(name)
    (BASE / "products" / "Cargo.toml").write_text(f'[workspace]\nmembers = {json.dumps(names)}\nresolver = "3"\n', encoding="utf-8")
    build(["cargo", "build", "--release", "--manifest-path", BASE / "products" / "Cargo.toml", "--target-dir", BASE / "cargo"])
    for name in names:
        place(name)
    # CLAP を直接書いた見本。VOLUND の口と同じ間違いをしないように、公式のヘッダーで作る
    raw = ["c++", "-std=c++17", "-O2", "-fPIC", "-shared", "-fvisibility=hidden", "-isystem", VOLUND / "third_party" / "clap" / "include", HERE / "products" / "raw.cpp"]
    faults = [name.removeprefix("raw_") for name in ("raw_none", *BROKEN_CLAP) if name.startswith("raw_")]
    with ThreadPoolExecutor(2) as pool:
        list(pool.map(lambda fault: build([*raw, f"-DBROKEN={fault}", "-o", BASE / f"raw_{fault}.clap"]), faults))


def inspect(name: str, codes: str = " ".join(temper.HOST), formats: tuple[str, ...] = ("clap", "vst3")) -> Report:
    """見本を 1 つ検査した結果"""
    knobs = () if name.startswith("raw") else ("--frame", "1") if name == "bare" else ("--frame", "1,2,3", "--mix", "2")
    report = Report("temper")
    temper.inspect({fmt: BASE / f"{name}.{fmt}" for fmt in formats}, codes.split(), report, limits={}, knobs=knobs, only_bypass=name == "bare")
    return report


class Samples(unittest.TestCase):
    def fails(self, name: str, codes: str, formats: tuple[str, ...]) -> None:
        """全部の項目を試して、codes の番号だけが、formats のどれでも落ちるか"""
        report = inspect(name, formats=formats)
        self.assertEqual({p["code"] for p in report.problems}, set(codes.split()), report.problems)
        for p in report.problems:
            for fmt in formats:
                self.assertIn(temper.NAMES[fmt], p["found"])
        self.assertEqual({s["code"] for s in report.skipped}, REPLAY if name.startswith(("raw", "writes")) else set(), report.skipped)

    def test_good(self) -> None:
        self.fails("good", "", ("clap", "vst3"))
        self.fails("full_scale", "", ("clap", "vst3"))
        self.fails("writes", "", ("clap", "vst3"))
        self.fails("bare", "", ("clap", "vst3"))
        self.fails("raw_none", "", ("clap",))

    def test_broken(self) -> None:
        for name, codes in BROKEN.items():
            with self.subTest(name):
                self.fails(name, codes, ("clap", "vst3"))
        for name, codes in BROKEN_CLAP.items():
            with self.subTest(name):
                self.fails(name, codes, ("clap",))

    def test_broken_at_other_rates(self) -> None:
        report = inspect("rate", "S02 S03")  # 48 kHz でだけ正しい
        (problem,) = report.problems
        self.assertEqual(problem["code"], "S02")
        self.assertIn("S03（44100・88200・96000・176400・192000 Hz）", problem["found"])

    def test_fixed_to_one_rate(self) -> None:
        for name in ("fixed_filter", "fixed_echo"):  # どのレートでもほかの検査には通るが、音が変わる
            with self.subTest(name):
                (problem,) = inspect(name, "S02").problems
                self.assertEqual(problem["code"], "S02")
                self.assertIn("96000 Hz と 192000 Hz", problem["found"])
                self.assertNotIn(" / ", problem["found"].replace("CLAP: ", ""), problem)

    def test_rates_wait_for_the_first(self) -> None:
        report = inspect("latency", "S02 S03")
        self.assertEqual([p["code"] for p in report.problems], ["S03"])
        self.assertIn("S03", report.skipped[0]["reason"])
        self.assertEqual([p["code"] for p in inspect("latency", "S02").problems], ["S02"])  # S03 を頼まれていなくても、見逃さない

    def test_endless_call(self) -> None:
        report = inspect("tempo_hangs", "S11", formats=("clap",))
        self.assertIn("10 秒たっても戻らない", report.problems[0]["found"])

    def test_crash(self) -> None:
        report = inspect("raw_crashes", "S11", formats=("clap",))
        self.assertIn("SIGABRT", report.problems[0]["found"])

    def test_cannot_open(self) -> None:
        report = inspect("crashes_on_open", "S01 S02 R01")
        self.assertEqual([p["code"] for p in report.problems], ["F01", "F02"])
        self.assertEqual({s["code"] for s in report.skipped}, {"S01", "S02", "R01"})


def missing(code: str) -> bool:
    name = f"{temper.VALIDATORS[code]}-validator"
    return shutil.which(os.environ.get(f"VOLUND_{temper.NAMES[temper.VALIDATORS[code]]}_VALIDATOR", name)) is None


class Official(unittest.TestCase):
    @unittest.skipIf(missing("F01"), "clap-validator がない")
    def test_clap(self) -> None:
        for name in ("raw_none", "good", "bare"):
            with self.subTest(name):
                self.assertEqual(inspect(name, "F01", ("clap",)).problems, [])
        (problem,) = inspect("raw_lost_value", "F01", ("clap",)).problems
        self.assertIn("state-reproducibility-basic", problem["found"])

    @unittest.skipIf(missing("F02"), "vst3-validator がない")
    def test_vst3(self) -> None:
        self.assertEqual(inspect("good", "F02", ("vst3",)).problems, [])
        (problem,) = inspect("same_number", "F02", ("vst3",)).problems
        self.assertEqual((problem["found"], problem["expected"]), ("VST3: 不合格 1（Scan Parameters）", "不合格 0"))
        self.assertIn("ID already used", problem["why"])


class Command(unittest.TestCase):
    """volund temper を、製品のフォルダで動かす"""

    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory(prefix="製品 の フォルダ ")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.settings(SETTINGS)
        self.build = self.root / "build"
        self.build.mkdir()

    def settings(self, text: str) -> None:
        (self.root / "volund.toml").write_text(text, encoding="utf-8")

    def place(self, name: str) -> None:
        """見本を、forge が作ったように build/ へ置く"""
        shutil.copy(BASE / f"{name}.clap", self.build / "Temper Test.clap")
        bundle = shutil.copytree(BASE / f"{name}.vst3", self.build / "Temper Test.vst3")
        for binary in bundle.rglob("*.so"):
            binary.rename(binary.with_name("Temper Test.so"))

    def temper(self, *words: str, code: int, **env: str) -> dict:
        command = [sys.executable, VOLUND / "bin" / "volund", "temper", *words, "--json"]
        done = subprocess.run(command, cwd=self.root, env=os.environ | env, capture_output=True, encoding="utf-8")
        self.assertEqual(done.returncode, code, done.stdout + done.stderr)
        return json.loads(done.stdout)

    def test_all(self) -> None:
        self.place("good")
        data = self.temper(code=0, VOLUND_CLAP_VALIDATOR="/nowhere", VOLUND_VST3_VALIDATOR="/nowhere")
        self.assertEqual(data["summary"], "47 項目中 27 合格、0 不合格、20 未実施")
        skipped = {s["code"]: s["reason"] for s in data["skipped"]}
        self.assertEqual(len(skipped), 20)
        self.assertIn("VOLUND_CLAP_VALIDATOR", skipped["F01"])
        saved = json.loads((self.root / data["files"]["report"]).read_text(encoding="utf-8"))
        self.assertEqual(saved.pop("results")[0]["code"], "open")
        self.assertEqual(saved, data)

    def test_quick(self) -> None:
        self.place("good")
        data = self.temper("--quick", code=0, VOLUND_CLAP_VALIDATOR="/nowhere")
        self.assertEqual(data["summary"], "18 項目中 12 合格、0 不合格、6 未実施")

    def test_only(self) -> None:
        self.place("block_length")
        data = self.temper("--only", "s01,R01,R03", code=1)
        self.assertEqual(data["summary"], "3 項目中 1 合格、1 不合格、1 未実施")
        (problem,) = data["problems"]
        self.assertEqual((problem["code"], problem["expected"]), ("S01", "-120 dBFS 未満"))
        self.assertEqual(self.temper("--only", "S99", code=2)["problems"][0]["title"], "知らない番号：S99")

    def test_relaxed(self) -> None:
        self.place("block_length")
        self.settings(SETTINGS + '[[temper.allow]]\ncheck = "S01"\nvalue = 6\nreason = "ためし"\n')
        data = self.temper("--only", "S01", code=0)
        self.assertEqual(data["relaxed"], [{"code": "S01", "value": 6, "reason": "ためし"}])
        self.assertEqual(data["summary"], "1 項目中 1 合格、0 不合格、0 未実施。基準をゆるめた項目 1（S01）")
        self.settings(SETTINGS + '[[temper.allow]]\ncheck = "S12"\nvalue = 6\nreason = "ためし"\n')
        self.assertIn("S12", self.temper("--only", "S12", code=2)["problems"][0]["title"])

    def test_not_built(self) -> None:
        self.assertEqual(self.temper(code=2)["problems"][0]["fix"], "volund forge")
        self.place("good")
        shutil.rmtree(self.build / "Temper Test.vst3")
        data = self.temper("--only", "S01", code=0)
        self.assertEqual([s["code"] for s in data["skipped"]], ["vst3"])

    def test_bad_settings(self) -> None:
        self.settings(SETTINGS.replace('version = "0.1.0"', "version = 1"))
        self.assertIn("プラグインの検査はしない", self.temper(code=2)["summary"])

    def test_record(self) -> None:
        self.assertIn("まだ作っていない", self.temper("--record", code=2)["summary"])


if __name__ == "__main__":
    unittest.main()
