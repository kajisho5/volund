"""volund forge のテスト。本物の cargo を動かす（Linux）

実行：python3 -m unittest discover -s tests/forge
"""

from __future__ import annotations

import json
import os
import platform
import plistlib
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

VOLUND = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(VOLUND / "tool"))

from volund import forge, project  # noqa: E402
from volund.report import Report  # noqa: E402

NAME = "鍛造 & Gain's (50%) #1; $HOME"
ENTRIES = ["GetPluginFactory", "ModuleEntry", "ModuleExit", "clap_entry"]
SOURCE = "src/lib.rs"
BENT = "x.tanh()"  # ひな形の中で、音を変えるために書き換える所

# rustc の前と後に、テストが決めたことをする
WRAPPER = """#!/bin/sh
eval "$BEFORE"
"$@" || exit
eval "$AFTER"
"""


def setUpModule() -> None:
    global BASE, WRAPPED
    holder = tempfile.TemporaryDirectory(prefix="日本語 と空白 ")
    unittest.addModuleCleanup(holder.cleanup)
    BASE = Path(holder.name).resolve()
    WRAPPED = {"RUSTC_WRAPPER": BASE / "wrapped-rustc"}
    WRAPPED["RUSTC_WRAPPER"].write_text(WRAPPER)
    WRAPPED["RUSTC_WRAPPER"].chmod(0o755)


def start(folder: Path, *words: str, volund: Path = VOLUND, **env: object) -> subprocess.Popen:
    env = os.environ | {name: str(value) for name, value in env.items()}
    command = [sys.executable, volund / "bin" / "volund", "-C", folder, *words, "--json"]
    return subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8")


def finish(child: subprocess.Popen) -> dict:
    out, err = child.communicate(timeout=100)
    return {"exit": child.returncode, "stderr": err} | (json.loads(out) if out else {})


class Case(unittest.TestCase):
    def setUp(self) -> None:
        """いつも同じ場所に、新しい製品を作る。cargo の置き場だけは前の試験から引き継いで、VOLUND を何度もコンパイルしない"""
        parent, kept = BASE / "製品", BASE / "引き継ぐ cargo"
        work = parent / "first-blade" / "build" / "cargo"
        if work.is_dir():
            work.rename(kept)
        shutil.rmtree(parent, ignore_errors=True)
        self.root = self.new(parent)
        if kept.exists():
            work.parent.mkdir()
            kept.rename(work)
        self.source = self.root / SOURCE
        self.good = self.source.read_text()
        self.louder = self.good.replace(BENT, f"{BENT} * 0.5")

    def new(self, parent: Path) -> Path:
        """volund new で作り、名前だけ変えた製品"""
        parent.mkdir()
        self.assertEqual(finish(start(parent, "new", "first-blade"))["exit"], 0)
        settings = parent / "first-blade" / "volund.toml"
        settings.write_text(settings.read_text().replace('"First Blade"', f'"{NAME}"'))
        return settings.parent

    def forge(self, *words: str, **more: object) -> dict:
        return finish(start(self.root, "forge", *words, **more))

    def made(self, root: Path | None = None, folder: str = "build") -> dict[str, bytes]:
        """できたファイルの中身"""
        folder = (root or self.root) / folder
        inside = folder / f"{NAME}.vst3" / "Contents" / f"{platform.machine()}-linux" / f"{NAME}.so"
        return {fmt: path.read_bytes() for fmt, path in (("clap", folder / f"{NAME}.clap"), ("vst3", inside)) if path.exists()}

    def ok(self, *words: str, **more: object) -> dict[str, bytes]:
        result = self.forge(*words, **more)
        self.assertEqual(result["exit"], 0, result)
        return self.made()

    def wrong(self, source: str, **more: object) -> dict:
        """source でビルドに失敗した結果"""
        self.source.write_text(source)
        result = self.forge(**more)
        self.source.write_text(self.good)
        self.assertEqual(result["exit"], 4, result)
        return result

    def only(self, result: dict) -> dict:
        """ただ 1 つの失敗"""
        self.assertEqual(len(result["problems"]), 1, result)
        return result["problems"][0]

    def compiled(self) -> list[str]:
        """最後の forge がコンパイルしたもの"""
        log = (self.root / "build" / "log" / "forge.log").read_text()
        return re.findall(r"^\s*Compiling (\S+) v", log, re.M)

    def places(self, result: dict) -> list[tuple[str, str, int]]:
        return [(p["code"], p["where"]["file"], p["where"]["line"]) for p in result["problems"]]

    def line(self, text: str, source: str | None = None) -> int:
        """text を含む、ただ 1 つの行の番号"""
        (number,) = (n for n, line in enumerate((source or self.good).splitlines(), 1) if text in line)
        return number


class Flow(Case):
    """何を作り直し、何を作り直さないか"""

    def test_rebuilds_only_what_changed(self) -> None:
        first = self.ok("--clean")
        self.assertEqual(first["clap"], first["vst3"])
        self.assertEqual(self.compiled(), ["volund", "first-blade"])
        before = self.source.stat()

        self.assertEqual(self.ok(), first)
        self.assertEqual(self.compiled(), [])

        self.source.write_text(self.louder)
        self.assertNotEqual(self.ok(), first)
        self.assertEqual(self.compiled(), ["first-blade"])

        self.source.write_text(self.good)
        os.utime(self.source, ns=(before.st_atime_ns, before.st_mtime_ns))  # 日付の古いファイルに戻す
        self.assertEqual(self.ok(), first)

        level = self.root / "src" / "level.rs"
        level.write_text("pub const LEVEL: f32 = 1.0;\n")
        self.source.write_text(self.louder.replace("0.5", "level::LEVEL") + "\nmod level;\n")
        same = self.ok()
        level.write_text("pub const LEVEL: f32 = 0.5;\n")
        self.assertNotEqual(self.ok(), same)
        self.assertEqual(self.compiled(), ["first-blade"])

        settings = self.root / "volund.toml"
        settings.write_text(settings.read_text().replace("0.1.0", "0.2.0"))
        self.assertIn(b"0.2.0", self.ok()["clap"])

    def test_a_linked_folder(self) -> None:
        """製品どうしで分け合うコードを、リンクで src/ に入れる"""
        shared = self.root / "shared"
        shared.mkdir()
        (shared / "half.rs").write_text("pub fn half(x: f32) -> f32 {\n    x * 0.5\n}\n")
        (self.root / "src" / "shared").symlink_to(shared, target_is_directory=True)
        self.source.write_text(self.good.replace(BENT, "half::half(x)") + '\n#[path = "shared/half.rs"]\nmod half;\n')
        first = self.ok()
        (shared / "half.rs").write_text("pub fn half(x: f32) -> f32 {\n    x * 0.25\n}\n")
        os.utime(shared / "half.rs", (0, 0))  # 日付の古いファイルに差し替えたとき
        self.assertNotEqual(self.ok(), first)

    def test_an_older_manifest(self) -> None:
        """Cargo.toml を、日付の古いものに戻す"""
        first = self.ok()
        manifest = self.root / "Cargo.toml"
        good, before = manifest.read_text(), manifest.stat()
        manifest.write_text(good.replace("[profile.release]", "[profile.release]\nopt-level = 1"))
        self.assertNotEqual(self.ok(), first)
        manifest.write_text(good)
        os.utime(manifest, ns=(before.st_atime_ns, before.st_mtime_ns))
        self.assertEqual(self.ok(), first)

    def test_saving_during_the_build(self) -> None:
        self.ok(**WRAPPED)
        (self.root / "louder.rs").write_text(self.louder)
        self.source.write_text(self.good + "\n")
        save = f'case "$*" in *{SOURCE}*) cp "{self.root}/louder.rs" "{self.source}";; esac'
        stale = self.ok(AFTER=save, **WRAPPED)
        fresh = self.ok(**WRAPPED)
        self.assertNotEqual(fresh, stale)
        self.assertEqual(self.ok("--clean", **WRAPPED), fresh)

    def test_options(self) -> None:
        self.assertEqual(self.forge("--format", "clap")["exit"], 0)
        self.assertEqual(list(self.made()), ["clap"])
        both = self.ok()
        self.assertEqual(list(both), ["clap", "vst3"])

        result = self.forge("--debug")
        self.assertEqual(result["exit"], 0)
        self.assertEqual(result["files"]["clap"], f"build/debug/{NAME}.clap")
        self.assertNotEqual(self.made(folder="build/debug"), both)
        self.assertEqual(self.made(), both)

        other = self.root / "build" / "temper" / "report.html"  # ほかのコマンドが作ったもの
        other.parent.mkdir()
        other.touch()
        self.assertEqual(self.ok("--clean"), both)  # 作り直しても、1 バイトも違わない
        self.assertEqual(self.compiled(), ["volund", "first-blade"])
        self.assertEqual(self.made(folder="build/debug"), {})
        self.assertTrue(other.exists())

    def test_formats_this_system_cannot_build(self) -> None:
        settings = self.root / "volund.toml"
        settings.write_text(settings.read_text() + '\n[formats]\nbuild = ["clap", "au", "aax"]\n')
        result = self.forge()
        self.assertEqual(result["exit"], 0, result)
        self.assertEqual([s["code"] for s in result["skipped"]], ["au", "aax"])
        self.assertEqual(list(self.made()), ["clap"])
        for words in (("au", "aax"), ("vst3",)):
            result = self.forge("--format", *words)
            self.assertEqual((result["exit"], [p["code"] for p in result["problems"]]), (2, ["usage"]))

    def test_ide(self) -> None:
        """forge を 1 度動かしたら、あとは cargo を直接使える。設定を変えたのに forge を忘れると、止まる"""
        self.ok()

        def cargo(*words: str) -> subprocess.CompletedProcess:
            env = os.environ | {"CARGO_TERM_COLOR": "never"}
            return subprocess.run(["cargo", *words], cwd=self.root, env=env, capture_output=True, encoding="utf-8")

        done = cargo("check")
        self.assertEqual((done.returncode, "warning" in done.stderr), (0, False), done.stderr)
        listed = subprocess.run(["git", "init", "-q", self.root], capture_output=True)
        self.assertEqual(listed.returncode, 0)
        seen = subprocess.run(["git", "-C", self.root, "status", "--porcelain", "-uall"], capture_output=True, encoding="utf-8").stdout
        self.assertNotRegex(seen, "target/|build/")
        self.assertIn("Cargo.lock", seen)

        settings = self.root / "volund.toml"
        settings.write_text(settings.read_text().replace("0.1.0", "0.2.0"))
        done = cargo("check")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("volund forge で build/volund.rs を作り直す", done.stderr)
        self.ok()
        self.assertEqual(cargo("check").returncode, 0)


class Contents(Case):
    """できたファイルの中身"""

    def test_nothing_about_this_computer(self) -> None:
        """作った人の名前や、フォルダの場所が、配るものに残らない"""
        home = BASE / "home of a person"
        shared = home / "shared"
        (shared / "src").mkdir(parents=True)
        (shared / "Cargo.toml").write_text('[package]\nname = "shared"\nedition = "2024"\n')
        (shared / "src" / "lib.rs").write_text("#[inline(never)]\npub fn first(x: &[f32]) -> f32 {\n    x[0]\n}\n")
        manifest = self.root / "Cargo.toml"
        manifest.write_text(manifest.read_text().replace("[dependencies]", f"[dependencies]\nshared = {{ path = {json.dumps(str(shared), ensure_ascii=False)} }}"))
        self.source.write_text(self.good.replace(BENT, "shared::first(&x.to_le_bytes().map(f32::from))"))
        rust = {"RUSTUP_HOME": os.environ.get("RUSTUP_HOME") or Path.home() / ".rustup", "CARGO_HOME": os.environ.get("CARGO_HOME") or Path.home() / ".cargo"}
        code = self.ok(HOME=home, USERPROFILE=home, **rust)["clap"]
        self.assertIn(b"/volund/src/", code)
        self.assertIn(b"~/shared/src/lib.rs", code)
        for place in (VOLUND, BASE, home, Path.home()):
            self.assertNotIn(f"{place}/".encode(), code)

    def test_only_the_entries_are_visible(self) -> None:
        for mode in ((), ("--debug",)):
            with self.subTest(mode=mode):
                self.assertEqual(self.forge(*mode)["exit"], 0)
                made = self.root / "build" / ("debug" if mode else "") / f"{NAME}.clap"
                listed = subprocess.run(["nm", "-D", "--defined-only", made], capture_output=True, encoding="utf-8")
                self.assertEqual(sorted(line.split()[-1] for line in listed.stdout.splitlines()), ENTRIES)


class Failures(Case):
    """失敗したときの、理由と場所"""

    def test_compile_errors(self) -> None:
        old = "        self.z = [0.0; 2];"
        line = self.line(old)
        for new, title in (
            ("        self.z = nothing;", "cannot find value `nothing` in this scope [E0425]"),
            ("        self.z = [0.0; 3];", "mismatched types [E0308]"),
            ("        self.z = = [0.0; 2];", "expected expression, found `=`"),
            ("        let _ = |s: &Setup| drop(s.buffer::<String>(4));", "`String` は、`buffer` に入れられない [E0277]"),  # VOLUND の中の決まり
        ):
            with self.subTest(new):
                result = self.wrong(self.good.replace(old, new))
                self.assertEqual(self.places(result), [("compile", SOURCE, line)])
                self.assertEqual(result["problems"][0]["title"], title)
        self.ok()

    def test_advice(self) -> None:
        """コンパイラが勧める直し方も伝える。ただの説明は、直し方として出さない"""
        problem = self.only(self.wrong(self.good.replace("TAU", "TAUX")))
        self.assertEqual(problem["fix"], "a similar name exists in the module: TAU")
        problem = self.only(self.wrong(self.good.replace("volund::plugin!(FirstBlade)", "volund::plugin!(u8)")))
        self.assertEqual(problem["title"], "`u8` に、音の処理がない [E0277]")
        self.assertNotIn("fix", problem)

    def test_the_macro(self) -> None:
        call = "volund::plugin!(FirstBlade);"
        problem = self.only(self.wrong(self.good.replace(call, "")))
        self.assertEqual((problem["code"], problem["title"], problem["where"]), ("link", "volund::plugin! がない", {"file": SOURCE}))
        twice = f"{self.good}{call}\n"
        result = self.wrong(twice)
        self.assertEqual(self.places(result), [("compile", SOURCE, len(twice.splitlines()))])
        self.assertIn("already defined", result["problems"][0]["title"])

    def test_an_undefined_function(self) -> None:
        source = self.good.replace("#![forbid(unsafe_code)]", 'unsafe extern "C" {\n    fn missing(x: f32) -> f32;\n}').replace(BENT, "unsafe { missing(x) }")
        problem = self.only(self.wrong(source))
        self.assertEqual(problem["code"], "link")
        self.assertRegex(problem["title"], "undefined (symbol: missing|reference to `missing')")

    def test_missing_tools(self) -> None:
        tools = BASE / "git だけ"
        tools.mkdir()
        (tools / "git").symlink_to(shutil.which("git"))
        nothing = {"PATH": tools, "CARGO_HOME": tools}
        shutil.rmtree(self.root / "build", ignore_errors=True)
        result = self.forge(**nothing)
        self.assertEqual((result["exit"], [p["title"] for p in result["problems"]]), (3, ["Rust がない"]))
        self.assertIn("rustup.rs", result["problems"][0]["fix"])
        self.assertFalse((self.root / "build").exists())
        self.assertEqual(self.forge(CARGO="no-such-cargo")["exit"], 3)

        real = Path(subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, encoding="utf-8", check=True).stdout.strip(), "bin")
        (tools / "cargo").symlink_to(real / "cargo")
        (tools / "rustc").symlink_to(real / "rustc")
        result = self.forge(**nothing)
        self.assertEqual((result["exit"], result["problems"][0]["found"]), (3, "linker `cc` not found"), result)
        self.assertIn("apt install gcc", result["problems"][0]["fix"])

        with mock.patch.dict(os.environ):
            del os.environ["PATH"]
            self.assertTrue(forge._environment(Report("forge"))["PATH"].startswith(os.defpath))

        old = tools / "old-cargo"
        old.write_text('#!/bin/sh\n[ "$1" = --version ] && echo "cargo 1.87.0 (99624be96 2025-05-06)" && exit\necho "error: feature edition2024 is required" >&2; exit 101\n')
        old.chmod(0o755)
        result = self.forge(CARGO=old)
        self.assertEqual((result["exit"], result["problems"][0]["found"], result["problems"][0]["expected"]), (3, "cargo 1.87.0 (99624be96 2025-05-06)", "1.88 以上"))

    def test_the_manifest_is_wrong(self) -> None:
        manifest = self.root / "Cargo.toml"
        good = manifest.read_text()

        def broken(old: str, new: str) -> dict:
            self.assertIn(old, good)
            manifest.write_text(good.replace(old, new))
            result = self.forge()
            manifest.write_text(good)
            self.assertEqual(result["exit"], 4, result)
            return result["problems"][0]

        problem = broken('edition = "2024"', "edition = ")
        self.assertEqual((problem["code"], problem["where"]), ("cargo", {"file": "Cargo.toml", "line": self.line("edition", good)}))
        self.assertIn('crate-type = ["cdylib"]', broken('crate-type = ["cdylib"]', "")["fix"])
        self.assertIn('panic = "abort"', broken("codegen-units = 1", 'codegen-units = 1\npanic = "abort"')["title"])
        manifest.unlink()
        self.assertEqual(self.forge()["problems"][0]["code"], "cargo")
        manifest.write_text(good)
        self.source.unlink()
        self.assertIn("src/lib.rs", self.forge()["problems"][0]["found"])
        self.source.write_text(self.good)
        self.ok()

    def test_inside_another_project(self) -> None:
        """上のフォルダに Cargo.toml があっても、ビルドできる"""
        (self.root.parent / "Cargo.toml").write_text('[workspace]\nmembers = ["other"]\n')
        self.ok()

    def test_dates_in_the_future(self) -> None:
        good = self.ok()
        late = time.time() + 3 * 24 * 3600
        for path in (self.source, self.root / "Cargo.toml", self.root / "build" / "volund.rs"):
            os.utime(path, (late, late))
        self.assertEqual(self.ok(), good)
        self.source.write_text(self.louder)
        self.assertNotEqual(self.ok(), good)

    def test_hard_names(self) -> None:
        first = self.ok()
        for name in ('a"b;c', "[2026] *?", "a\\b ${HOME}", "#1 'x'"):
            with self.subTest(name):
                self.root = self.root.rename(self.root.with_name(name))
                self.assertEqual(self.ok(), first)  # 置き場所は、できるものに影響しない

    def test_cannot_write(self) -> None:
        shutil.rmtree(self.root / "build", ignore_errors=True)
        (self.root / "build").touch()  # フォルダのはずの所に、ファイルがある
        result = self.forge()
        self.assertEqual((result["exit"], [(p["code"], p["where"]["file"]) for p in result["problems"]]), (4, [("file", str(self.root / "build"))]))

    def test_a_failed_check_stops_everything(self) -> None:
        settings = self.root / "volund.toml"
        settings.write_text(settings.read_text().replace("0.1.0", "いち"))
        shutil.rmtree(self.root / "build", ignore_errors=True)
        self.assertEqual(self.forge()["exit"], 2)
        self.assertFalse((self.root / "build").exists())


class Stopped(Case):
    """途中で止めても、次に壊れない"""

    HALF = 'for o; do case "$o" in --out-dir) next=1;; *) [ -n "$next" ] && echo half > "$o/libfirst_blade.so"; next=;; esac; done'

    def stop(self, how: signal.Signals, during: str) -> int:
        """during を含むコンパイルの途中で、forge に how を送る"""
        begun = self.root / "begun"
        begun.unlink(missing_ok=True)
        half = f'case "$*" in *"{during}"*) {self.HALF}; : > "{begun}"; sleep 1;; esac'
        child = start(self.root, "forge", BEFORE=half, **WRAPPED)
        while not begun.exists() and child.poll() is None:
            time.sleep(0.02)
        child.send_signal(how)
        return finish(child)["exit"]

    def test_while_compiling(self) -> None:
        good = self.ok(**WRAPPED)
        for how, code in ((signal.SIGINT, 130), (signal.SIGTERM, 130), (signal.SIGKILL, -9)):
            with self.subTest(how=how):
                self.source.write_text(self.good + "\n")
                self.assertEqual(self.stop(how, SOURCE), code)
                (self.root / "build" / f".{NAME}.clap.tmp").touch()  # 置き換える直前に止められたときの残り
                self.assertEqual(self.ok(**WRAPPED), good)
                self.assertEqual(list(self.root.glob("build/**/.*.tmp")), [])

    def test_the_first_build(self) -> None:
        """VOLUND を作っている途中"""
        shutil.rmtree(self.root / "build", ignore_errors=True)
        self.assertEqual(self.stop(signal.SIGKILL, "crate-name volund"), -9)
        self.ok(**WRAPPED)

    def test_when_only_cargo_or_rustc_is_killed(self) -> None:
        """メモリが足りないときなどに、OS が 1 つだけを止める"""
        good = self.ok(**WRAPPED)
        for name, target in (("cargo", "$PPID"), ("rustc", "$$")):
            with self.subTest(name):
                self.source.write_text(self.good + "\n")
                result = self.forge(BEFORE=f'case "$*" in *{SOURCE}*) {self.HALF}; kill -9 {target}; exit 1;; esac', **WRAPPED)
                self.assertEqual(result["exit"], 4)
                self.assertTrue(result["problems"])
                self.assertEqual(self.ok(**WRAPPED), good)


class Shared(Case):
    def test_two_at_once(self) -> None:
        other = self.new(BASE / "もう 1 つの製品")
        children = [start(root, "forge") for root in (self.root, other, self.root)]
        self.assertEqual([finish(child)["exit"] for child in children], [0, 0, 0])
        self.assertEqual(self.made(), self.made(other))

    def test_changing_volund(self) -> None:
        """VOLUND のフォルダにも、日本語と空白がある"""
        volund = BASE / "直す VOLUND"
        for name in ("bin", "src", "tool"):
            shutil.copytree(VOLUND / name, volund / name, ignore=shutil.ignore_patterns("__pycache__"))
        shutil.copy(VOLUND / "Cargo.toml", volund)
        self.assertEqual(self.ok(volund=volund), self.ok())  # VOLUND の置き場所も、できるものに影響しない
        first = self.ok(volund=volund)
        source = volund / "src" / "runtime" / "frame.rs"
        good, before = source.read_text(), source.stat()
        limit = "AUTO_LIMIT_DB: f64 = 18.0;"
        self.assertIn(limit, good)
        source.write_text(good.replace(limit, limit.replace("18", "12")))
        self.assertNotEqual(self.ok(volund=volund), first)
        source.write_text(good)
        os.utime(source, ns=(before.st_atime_ns, before.st_mtime_ns))
        self.assertEqual(self.ok(volund=volund), first)
        source.write_text(good.replace(limit, limit.replace("18.0", "nothing")))
        result = self.forge(volund=volund)
        self.assertEqual((result["exit"], result["problems"][0]["where"]["file"]), (4, str(source)))


class Layout(Case):
    """ほかの OS での、できたものの形"""

    def place(self, system: str, fmt: str) -> tuple[Path, set[str]]:
        product = project.load(self.root, Report("forge"))
        with mock.patch("sys.platform", system):
            out = forge._place(product, fmt, b"code", self.root / system)
        return out, {path.relative_to(out).as_posix() for path in out.rglob("*") if path.is_file()}

    def test_windows(self) -> None:
        out, inside = self.place("win32", "vst3")
        self.assertEqual((out.name, inside), (f"{NAME}.vst3", {f"Contents/x86_64-win/{NAME}.vst3"}))
        self.assertTrue(self.place("win32", "clap")[0].is_file())

    def test_macos(self) -> None:
        for fmt in ("clap", "vst3"):
            with self.subTest(fmt=fmt):
                out, inside = self.place("darwin", fmt)
                self.assertEqual((out.name, inside), (f"{NAME}.{fmt}", {"Contents/Info.plist", "Contents/PkgInfo", f"Contents/MacOS/{NAME}"}))
                info = plistlib.loads((out / "Contents" / "Info.plist").read_bytes())
                self.assertEqual((info["CFBundleExecutable"], info["CFBundleIdentifier"]), (NAME, f"com.example.first-blade.{fmt}"))


if __name__ == "__main__":
    unittest.main()
