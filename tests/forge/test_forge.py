"""volund forge のテスト。本物の CMake・ninja・g++・clang++ を動かす（Linux）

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
from types import SimpleNamespace
from unittest import mock

VOLUND = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(VOLUND / "tool"))

from volund import forge, lock, project  # noqa: E402
from volund.report import Report  # noqa: E402

NAME = "鍛造 & Gain's (50%) #1; $HOME"
ENTRIES = {"clap": ["clap_entry"], "vst3": ["GetPluginFactory", "ModuleEntry", "ModuleExit"]}
SOURCE = "src/first_blade.cpp"

# コンパイルの前と後に、テストが決めたことをするコンパイラ
WRAPPER = """#!/bin/sh
eval "$BEFORE"
g++ "$@" || exit
eval "$AFTER"
"""


def setUpModule() -> None:
    global BASE, CACHE, CXX
    holder = tempfile.TemporaryDirectory(prefix="日本語 と空白 ")
    unittest.addModuleCleanup(holder.cleanup)
    BASE = Path(holder.name).resolve()
    CACHE, CXX = BASE / "キャッシュ 1", BASE / "wrapped-g++"
    CXX.write_text(WRAPPER)
    CXX.chmod(0o755)
    settings = {"VOLUND_CACHE": str(CACHE), "CXX": "g++", "CMAKE_BUILD_PARALLEL_LEVEL": os.environ.get("CMAKE_BUILD_PARALLEL_LEVEL", "2")}
    unittest.enterModuleContext(mock.patch.dict(os.environ, settings))


def start(folder: Path, *words: str, volund: Path = VOLUND, **env: object) -> subprocess.Popen:
    env = os.environ | {name: str(value) for name, value in env.items()}
    command = [sys.executable, volund / "bin" / "volund", "-C", folder, *words, "--json"]
    return subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8")


def finish(child: subprocess.Popen) -> dict:
    out, err = child.communicate(timeout=100)
    return {"exit": child.returncode, "stderr": err} | (json.loads(out) if out else {})


def kits(cache: Path) -> list[str]:
    """キャッシュにある土台と、作りかけ"""
    return sorted(path.name for path in (cache / "kit").iterdir() if path.is_dir())


class Case(unittest.TestCase):
    def setUp(self) -> None:
        self.root = self.new()
        self.source = self.root / SOURCE
        self.good = self.source.read_text()
        self.louder = self.good.replace("std::tanh(x)", "std::tanh(x) * 0.5f")

    def new(self, folder: str = "") -> Path:
        """volund new で作り、名前だけ変えた製品"""
        parent = BASE / f"{self.id().rpartition('.')[2]}{folder}"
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

    def compiled(self) -> list[str]:
        """最後の forge がコンパイルしたファイル"""
        log = (self.root / "build" / "log" / "forge.log").read_text()
        return re.findall(r"Building CXX object CMakeFiles/(\S+)\.o$", log, re.M)

    def places(self, result: dict) -> list[tuple[str, str, int]]:
        return [(p["code"], p["where"]["file"], p["where"]["line"]) for p in result["problems"]]


class Flow(Case):
    """何を作り直し、何を作り直さないか"""

    def test_rebuilds_only_what_changed(self) -> None:
        first = self.ok()
        kit = {path: path.stat().st_mtime_ns for path in CACHE.glob("kit/*/*")}
        before = self.source.stat()

        self.assertEqual(self.ok(), first)
        self.assertEqual(self.compiled(), [])

        self.source.write_text(self.louder)
        louder = self.ok()
        self.assertEqual(self.compiled(), [f"plugin.dir/{SOURCE}"])
        self.assertNotEqual(louder, first)

        self.source.write_text(self.good)
        os.utime(self.source, ns=(before.st_atime_ns, before.st_mtime_ns))  # 日付の古いファイルに戻す
        self.assertEqual(self.ok(), first)

        header = self.root / "src" / "level.hpp"
        header.write_text("inline constexpr float kLevel = 1.0f;\n")
        self.source.write_text('#include "level.hpp"\n' + self.louder.replace("0.5f", "kLevel"))
        same = self.ok()
        header.write_text("inline constexpr float kLevel = 0.5f;\n")
        self.assertNotEqual(self.ok(), same)
        self.assertEqual(self.compiled(), [f"plugin.dir/{SOURCE}"])

        (self.root / "src" / "more.cpp").write_text("float more() { return 1.0f; }\n")
        self.ok()
        self.assertEqual(self.compiled(), ["plugin.dir/src/more.cpp"])

        settings = self.root / "volund.toml"
        settings.write_text(settings.read_text().replace("0.1.0", "0.2.0"))
        self.assertIn(b"0.2.0", self.ok()["clap"])

        self.assertEqual({path: path.stat().st_mtime_ns for path in CACHE.glob("kit/*/*")}, kit)

    def test_a_linked_folder(self) -> None:
        """製品どうしで分け合う C++ を、リンクで src/ に入れる"""
        shared = self.root / "shared"
        shared.mkdir()
        (shared / "half.cpp").write_text("float half(float x) { return x * 0.5f; }\n")
        (self.root / "src" / "shared").symlink_to(shared, target_is_directory=True)
        self.source.write_text("float half(float);\n" + self.good.replace("std::tanh(x)", "half(x)"))
        first = self.ok()
        (shared / "half.cpp").write_text("float half(float x) { return x * 0.25f; }\n")
        os.utime(shared / "half.cpp", (0, 0))  # 日付の古いファイルに差し替えたとき
        self.assertNotEqual(self.ok(), first)

    def test_an_older_list(self) -> None:
        """CMakeLists.txt を、日付の古いものに戻す"""
        listing = self.root / "CMakeLists.txt"
        good, before = listing.read_text(), listing.stat()
        listing.write_text(good + "message(FATAL_ERROR だめ)\n")
        self.assertEqual(self.forge()["exit"], 4)
        listing.write_text(good + "target_compile_definitions(plugin PRIVATE LOUD)\n")
        level = "#ifdef LOUD\nconstexpr float k = 0.5f;\n#else\nconstexpr float k = 1.0f;\n#endif\n"
        self.source.write_text(level + self.good.replace("std::tanh(x)", "std::tanh(x) * k"))
        loud = self.ok()
        listing.write_text(good)
        os.utime(listing, ns=(before.st_atime_ns, before.st_mtime_ns))
        self.assertNotEqual(self.ok(), loud)

    def test_saving_during_the_build(self) -> None:
        self.ok(CXX=CXX)
        (self.root / "louder.cpp").write_text(self.louder)
        self.source.write_text(self.good + "\n")
        save = f'case "$*" in *{SOURCE}*) cp "{self.root}/louder.cpp" "{self.source}";; esac'
        stale = self.ok(CXX=CXX, AFTER=save)
        fresh = self.ok(CXX=CXX)
        self.assertNotEqual(fresh, stale)
        self.assertEqual(self.ok("--clean", CXX=CXX), fresh)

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
        kit = kits(CACHE)
        self.assertEqual(self.ok("--clean"), both)
        self.assertEqual(self.made(folder="build/debug"), {})
        self.assertTrue(other.exists())
        self.assertEqual(kits(CACHE), kit)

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
        """VOLUND_DIR だけを渡して、CMake を直接使う"""
        work = self.root / "ide"

        def cmake(*words: object, ok: bool = True) -> str:
            done = subprocess.run(["cmake", *words], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8")
            self.assertEqual(done.returncode == 0, ok, done.stdout)
            return done.stdout

        cmake("-S", self.root, "-B", work, "-G", "Unix Makefiles", "-DCMAKE_BUILD_TYPE=Release", f"-DVOLUND_DIR={VOLUND}")
        cmake("--build", work)
        first = self.made(folder="ide")
        self.assertEqual(first, self.ok())
        settings = self.root / "volund.toml"
        settings.write_text(settings.read_text().replace("0.1.0", "0.2.0"))
        cmake("--build", work)
        self.assertIn(b"0.2.0", self.made(folder="ide")["vst3"])

        settings.write_text(settings.read_text() + '[[param]]\nid = "x"\n' * 20)
        log = self.root / "build" / "log" / "forge.txt"
        self.assertIn(f"全部は {log}", cmake("--build", work, ok=False))
        self.assertEqual(log.read_text(encoding="utf-8").count("C02"), 19)  # 同じ id


class Symbols(Case):
    def test_only_the_entry_is_visible(self) -> None:
        for compiler in ("g++", "clang++"):
            for mode in ((), ("--debug",)):
                with self.subTest(compiler=compiler, mode=mode):
                    result = self.forge(*mode, CXX=compiler)
                    self.assertEqual(result["exit"], 0, result)
                    work = self.root / "build" / "cmake" / ("debug" if mode else "release")
                    for fmt, names in ENTRIES.items():
                        listed = subprocess.run(["nm", "-D", "--defined-only", work / f"{fmt}.so"], capture_output=True, encoding="utf-8")
                        self.assertEqual(sorted(line.split()[-1] for line in listed.stdout.splitlines()), names)


class Failures(Case):
    """失敗したときの、理由と場所"""

    def test_compile_errors(self) -> None:
        line = self.good.splitlines().index("    void reset() override { z_[0] = z_[1] = 0.0f; }") + 1
        wrong = (
            ("void reset() override { z_[0] = nothing; }", line),
            ("void reset() override { z_[0] = 0.0f }", line),
            ("void reset() override {} void prepare(const volund::Setup& s) override { s.buffer<std::string>(4); }", line),  # VOLUND のヘッダーの中で止まる
            (
                "template <class T> void grab(const volund::Setup& s) { s.buffer<T>(4); }\n"  # 使った場所が 2 行並ぶ
                "void reset() override {} void prepare(const volund::Setup& s) override { grab<std::string>(s); }",
                line,
            ),
            ("void missing() override {}", line),
        )
        for compiler in ("g++", "clang++"):
            for text, line in wrong:
                with self.subTest(compiler=compiler, text=text):
                    self.source.write_text("#include <string>\n" + self.good.replace("void reset() override { z_[0] = z_[1] = 0.0f; }", text))
                    result = self.forge(CXX=compiler)
                    self.assertEqual(result["exit"], 4)
                    self.assertEqual(self.places(result), [("compile", SOURCE, line + 1)])
        self.source.write_text(self.good)
        self.ok()

    def test_the_macro(self) -> None:
        for compiler in ("g++", "clang++"):
            with self.subTest(compiler=compiler):
                self.source.write_text(re.sub("(?m)^VOLUND_PLUGIN.*", "", self.good))
                missing = self.forge(CXX=compiler)
                self.source.write_text(self.good)
                (self.root / "src" / "copy.cpp").write_text(self.good)
                twice = self.forge(CXX=compiler)
                (self.root / "src" / "copy.cpp").unlink()
                for result, title in ((missing, "VOLUND_PLUGIN がない"), (twice, "VOLUND_PLUGIN が 2 つ以上ある")):
                    self.assertEqual(result["exit"], 4)
                    self.assertEqual([p["title"] for p in result["problems"]], [title])

    def test_the_class_name(self) -> None:
        """volund.toml の plugin.class と、C++ のクラス名が違う"""
        name = re.search(r"VOLUND_PLUGIN\((\w+)\)", self.good)[1]
        for compiler in ("g++", "clang++"):
            with self.subTest(compiler=compiler):
                source = re.sub(rf"\b{name}\b", "Another", self.good)
                self.source.write_text(source)
                result = self.forge(CXX=compiler)
                self.assertEqual(result["exit"], 4)
                self.assertIn("plugin.class", result["problems"][0]["title"])
                self.assertEqual(self.places(result), [("compile", SOURCE, source.splitlines().index("VOLUND_PLUGIN(Another)") + 1)])
        inside = self.good.replace(f"class {name}", f"namespace mine {{\nclass {name}").replace(f"VOLUND_PLUGIN({name})", f"}}\nVOLUND_PLUGIN(mine::{name})")
        self.source.write_text(inside)
        self.ok()

    def test_an_undefined_function(self) -> None:
        self.source.write_text("float missing();\n" + self.good.replace("std::tanh(x)", "missing()"))
        for compiler in ("g++", "clang++"):
            result = self.forge(CXX=compiler)
            self.assertEqual(result["exit"], 4)
            self.assertEqual([p["title"] for p in result["problems"]], ["undefined reference to `missing()'"])

    def test_missing_tools(self) -> None:
        tools = BASE / "git だけ"
        tools.mkdir()
        (tools / "git").symlink_to(shutil.which("git"))
        result = self.forge(PATH=tools, CXX="")
        self.assertEqual(result["exit"], 3)
        self.assertEqual([p["title"] for p in result["problems"]], ["cmake がない", "ninja がない", "C++ のコンパイラがない"])
        self.assertTrue(all("apt install" in p["fix"] for p in result["problems"]))
        self.assertFalse((self.root / "build").exists())
        self.assertEqual(self.forge(CXX="no-such-compiler")["exit"], 3)

        with mock.patch.dict(os.environ):
            del os.environ["PATH"]
            self.assertEqual(forge.environment(Report("forge"))["PATH"], os.defpath)

        old = tools / "cmake"
        old.write_text("#!/bin/sh\necho cmake version 3.20.6\n")
        old.chmod(0o755)
        result = self.forge(PATH=f"{tools}:{os.environ['PATH']}")
        self.assertEqual((result["exit"], result["problems"][0]["found"]), (3, "cmake version 3.20.6"))

    def test_the_product_folder_is_wrong(self) -> None:
        listing = self.root / "CMakeLists.txt"
        text = listing.read_text()
        listing.write_text(text + "volund_add_plugins()\n")
        result = self.forge()
        self.assertEqual((result["exit"], self.places(result)), (4, [("cmake", "CMakeLists.txt", len(text.splitlines()) + 1)]))
        listing.unlink()
        self.assertEqual(self.forge()["exit"], 4)
        listing.write_text(text)
        self.source.unlink()
        result = self.forge()
        self.assertEqual((result["exit"], result["problems"][0]["title"]), (4, "src/ に C++ のファイル（.cpp）がない"))
        self.source.write_text(self.good)
        self.ok()

    def test_a_broken_work_folder(self) -> None:
        """CMake が作ったものが壊れていたら、作り直す"""
        good = self.ok()
        work = self.root / "build" / "cmake" / "release"
        listing = self.root / "CMakeLists.txt"
        for name, broken in (("build.ninja", "rule"), ("CMakeCache.txt", ""), ("CMakeFiles/rules.ninja", "rule"), ("volund.json", "{}")):
            with self.subTest(name):
                (work / name).write_text(broken)
                listing.write_text(listing.read_text() + "\n")  # CMake をやり直させる
                self.assertEqual(self.ok(), good)

    def test_dates_in_the_future(self) -> None:
        good = self.ok()
        late = time.time() + 3 * 24 * 3600
        for path in (self.root / "CMakeLists.txt", self.source, self.root / "build" / "gen" / "formats.cmake", next(CACHE.glob("kit/*/libclap.a"))):
            with self.subTest(path.name):
                os.utime(path, (late, late))
                result = self.forge()
                self.assertEqual((result["exit"], self.made()), (0, good), result)
                self.assertLess(path.stat().st_mtime, time.time() + 1)
                named = [str(path.relative_to(self.root))] if path.is_relative_to(self.root) else []  # キャッシュのアーカイブは、黙って直す
                self.assertEqual([p["where"]["file"] for p in result["problems"]], named)

    def test_names_cmake_cannot_handle(self) -> None:
        for name in ('src/a"b.cpp', "src/a[b.cpp", "src/${a}.cpp"):
            with self.subTest(name):
                (self.root / name).touch()
                result = self.forge()
                self.assertEqual((result["exit"], [p["where"]["file"] for p in result["problems"]]), (2, [name]))
                (self.root / name).unlink()
        self.assertEqual(self.forge(VOLUND_CACHE=BASE / "a;b")["exit"], 2)
        self.root = self.root.rename(self.root.with_name("a;b"))
        self.assertEqual(self.forge()["exit"], 2)
        self.assertFalse((self.root / "build").exists())
        self.root = self.root.rename(self.root.with_name("[2026] *?"))  # 記号でも、扱えるもの
        self.ok()

    def test_cannot_write(self) -> None:
        (self.root / "build").touch()  # フォルダのはずの所に、ファイルがある
        result = self.forge()
        self.assertEqual((result["exit"], [(p["code"], p["where"]["file"]) for p in result["problems"]]), (4, [("file", str(self.root / "build"))]))

    def test_a_failed_check_stops_everything(self) -> None:
        settings = self.root / "volund.toml"
        settings.write_text(settings.read_text().replace("0.1.0", "いち"))
        self.assertEqual(self.forge()["exit"], 2)
        self.assertFalse((self.root / "build").exists())


class Stopped(Case):
    """途中で止めても、次に壊れない"""

    def stop(self, how: signal.Signals, during: str, **env: object) -> int:
        """during を含むコンパイルの途中で、forge に how を送る"""
        begun = self.root / "begun"
        begun.unlink(missing_ok=True)
        half = f'case "$*" in *{during}*-o*|*-o*{during}*) : > "{begun}"; for o; do case "$o" in *.o) echo half > "$o";; esac; done; sleep 1;; esac'
        child = start(self.root, "forge", CXX=CXX, BEFORE=half, **env)
        while not begun.exists() and child.poll() is None:
            time.sleep(0.02)
        child.send_signal(how)
        return finish(child)["exit"]

    def test_while_compiling_the_product(self) -> None:
        good = self.ok(CXX=CXX)
        for how, code in ((signal.SIGINT, 130), (signal.SIGTERM, 130), (signal.SIGKILL, -9)):
            with self.subTest(how=how):
                self.source.write_text(self.good + "\n")
                self.assertEqual(self.stop(how, SOURCE), code)
                (self.root / "build" / f".{NAME}.clap.tmp").touch()  # 置き換える直前に止められたときの残り
                self.assertEqual(self.ok(CXX=CXX), good)
                self.assertEqual(list(self.root.glob("build/**/.*.tmp")), [])

    def test_when_only_ninja_is_killed(self) -> None:
        """メモリが足りないときなどに、OS が ninja だけを止める"""
        good = self.ok(CXX=CXX)
        ninja = 'p=$PPID; while [ "$(cat /proc/$p/comm)" != ninja ]; do p=$(cut -d" " -f4 /proc/$p/stat); done'
        half = f'case "$*" in *{SOURCE}*) for o; do case "$o" in *.o) echo half > "$o";; esac; done; {ninja}; kill -9 $p; exit 1;; esac'
        self.source.write_text(self.good + "\n")
        self.assertEqual(self.forge(CXX=CXX, BEFORE=half)["exit"], 4)
        self.assertEqual(self.ok(CXX=CXX), good)

    def test_while_making_the_kit(self) -> None:
        cache = BASE / "止めるキャッシュ"
        for how in (signal.SIGTERM, signal.SIGKILL):
            with self.subTest(how=how):
                shutil.rmtree(cache, ignore_errors=True)
                self.stop(how, "clap.cpp", VOLUND_CACHE=cache)
                self.ok(CXX=CXX, VOLUND_CACHE=cache)
                self.assertEqual(len(kits(cache)), 1)


class Shared(Case):
    """土台のキャッシュ"""

    def test_two_at_once(self) -> None:
        cache = BASE / "取り合うキャッシュ"
        other = self.new(" もう 1 つ")
        children = [start(root, "forge", VOLUND_CACHE=cache) for root in (self.root, other, self.root)]
        self.assertEqual([finish(child)["exit"] for child in children], [0, 0, 0])
        self.assertEqual(self.made(), self.made(other))
        self.assertEqual(len(kits(cache)), 1)

    def test_a_broken_cache(self) -> None:
        cache = BASE / "壊すキャッシュ"
        good = self.ok(VOLUND_CACHE=cache)
        for name, damage in (
            ("libclap.a", Path.unlink),
            ("libclap.a", lambda path: path.write_bytes(b"")),  # つなぐことはできて、入口のないプラグインになる
            ("libruntime.a", lambda path: path.write_bytes(path.read_bytes()[:5000])),
            ("sums.txt", lambda path: path.write_bytes(b"")),
        ):
            for words in ((), ("--clean",)):
                with self.subTest(name, words=words):
                    (archive,) = cache.glob(f"kit/*/{name}")
                    damage(archive)
                    self.assertEqual(self.ok(*words, VOLUND_CACHE=cache), good)

    def test_a_cache_that_cannot_be_written(self) -> None:
        result = self.forge(VOLUND_CACHE="/proc/volund")
        self.assertEqual(result["exit"], 4)
        self.assertIn("VOLUND_CACHE", result["problems"][0]["title"])

    def test_changing_volund(self) -> None:
        """VOLUND のフォルダにも、日本語と空白がある"""
        cache, volund = BASE / "直すキャッシュ", BASE / "直す VOLUND"
        for name in ("bin", "cmake", "include", "src", "third_party", "tool"):
            shutil.copytree(VOLUND / name, volund / name, ignore=shutil.ignore_patterns("__pycache__"))
        more = {"volund": volund, "VOLUND_CACHE": cache, "CXX": CXX}
        first = self.ok(**more)
        source = volund / "src" / "formats" / "clap.cpp"
        good = source.read_text()

        source.write_text(good + "// 変えた\n")
        self.ok(**more)
        self.assertEqual(len(kits(cache)), 2)

        # 作っている間に変わったら、その土台は残さない
        source.write_text(good + "// もう一度\n")
        change = f'case "$*" in *clap.cpp*) echo "#error" > "{source}";; esac'
        result = self.forge("--clean", AFTER=change, **more)
        self.assertEqual(result["exit"], 4)
        self.assertIn("もう一度実行する", result["problems"][0]["title"])
        self.assertEqual(len(kits(cache)), 2)

        source.write_text(good)
        self.assertEqual(self.ok(**more), first)
        self.assertEqual(len(kits(cache)), 2)


class Parsing(unittest.TestCase):
    """この PC では出せない形"""

    def test_other_encodings(self) -> None:
        log = BASE / "cp932.log"
        log.write_bytes("fatal error C1083: 開けません".encode("cp932"))
        with mock.patch.object(forge.locale, "getencoding", return_value="cp932"):
            self.assertEqual(forge._read(log), "fatal error C1083: 開けません")

    def test_msvc(self) -> None:
        text = r"""
[1/3] Building CXX object CMakeFiles\plugin.dir\src\plugin.cpp.obj
FAILED: CMakeFiles/plugin.dir/src/plugin.cpp.obj
/w (1)/src/plugin.cpp(7): error C2065: 'nothing': undeclared identifier
/w (1)/src/plugin.cpp(7): error C2065: 'nothing': undeclared identifier
/w (1)/src/plugin.cpp(8): warning C4189: 'x': local variable is initialized but not referenced
/volund/include/volund/volund.hpp(152): error C2338: static_assert failed: 'only numbers'
/volund/include/volund/volund.hpp(152): note: the template instantiation context (the oldest one first) is
/w (1)/src/plugin.cpp(12): note: see reference to function template instantiation 'T *volund::Setup::buffer<std::string>(int)' being compiled
/w (1)/src/plugin.cpp(20,5): fatal error C1083: Cannot open include file: 'none.hpp': No such file or directory
"""
        self.assertEqual(
            [error[:2] for error in forge.compile_errors(text, Path("/w (1)"))],
            [("src/plugin.cpp", 7), ("src/plugin.cpp", 12), ("src/plugin.cpp", 20)],
        )

    def test_linkers(self) -> None:
        missing = (
            '  "volund::detail::product()", referenced from:',
            "libclap.lib(clap.cpp.obj) : error LNK2019: unresolved external symbol "
            '"struct volund::detail::Product const & __cdecl volund::detail::product(void)" (?p@@YA) referenced in function "x"',
            "ld.lld: error: undefined symbol: volund::detail::product()",
        )
        twice = (
            "duplicate symbol 'volund::detail::product()' in:",
            'b.cpp.obj : error LNK2005: "struct volund::detail::Product const & __cdecl volund::detail::product(void)" (?p@@YA) already defined in a.cpp.obj',
        )
        for texts, title in ((missing, "VOLUND_PLUGIN がない"), (twice, "VOLUND_PLUGIN が 2 つ以上ある")):
            for text in texts:
                with self.subTest(text=text):
                    report = Report("forge")
                    report.files["log"] = "build/log/forge.log"
                    forge._explain(text, SimpleNamespace(root=Path("/w"), cls="Gain"), report)
                    self.assertEqual([p["title"] for p in report.problems], [title])


class Layout(Case):
    """ほかの OS での、できたものの形"""

    def place(self, system: str, fmt: str) -> tuple[Path, set[str]]:
        report = Report("forge")
        product = project.load(self.root, report)
        binary = self.root / "raw"
        binary.write_bytes(b"code")
        with mock.patch("sys.platform", system):
            out = forge.place(product, lock.update(product, report), fmt, binary, self.root / system)
        return out, {path.relative_to(out).as_posix() for path in out.rglob("*") if path.is_file()}

    def test_windows(self) -> None:
        out, inside = self.place("win32", "vst3")
        self.assertEqual((out.name, inside), (f"{NAME}.vst3", {f"Contents/x86_64-win/{NAME}.vst3"}))
        self.assertTrue(self.place("win32", "clap")[0].is_file())

    def test_macos(self) -> None:
        for fmt, suffix in (("clap", "clap"), ("vst3", "vst3"), ("au", "component")):
            with self.subTest(fmt=fmt):
                out, inside = self.place("darwin", fmt)
                self.assertEqual((out.name, inside), (f"{NAME}.{suffix}", {"Contents/Info.plist", "Contents/PkgInfo", f"Contents/MacOS/{NAME}"}))
                info = plistlib.loads((out / "Contents" / "Info.plist").read_bytes())
                self.assertEqual((info["CFBundleExecutable"], info["CFBundleIdentifier"]), (NAME, f"com.example.first-blade.{fmt}"))
                self.assertEqual("AudioComponents" in info, fmt == "au")
        self.assertEqual(info["AudioComponents"][0]["version"], 0x000100)
        settings = self.root / "volund.toml"
        settings.write_text(settings.read_text().replace("0.1.0", "2.256.70000"))
        out, _ = self.place("darwin", "au")
        self.assertEqual(plistlib.loads((out / "Contents" / "Info.plist").read_bytes())["AudioComponents"][0]["version"], 0x02FFFF)  # 桁があふれて 3.0.0 を追い越さない


if __name__ == "__main__":
    unittest.main()
