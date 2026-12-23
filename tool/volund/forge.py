"""volund forge：製品のヘッダーを作り、CMake でビルドして、build/ に置く（docs/spec.md 13 章）

ビルドの中身は cmake/volund.cmake にある。IDE で開いたときは、そこから逆に prepare と place が呼ばれる（いちばん下）。
"""

from __future__ import annotations

import contextlib
import functools
import json
import locale
import os
import platform
import plistlib
import re
import shlex
import shutil
import signal
import subprocess
import sys
import time
from argparse import ArgumentParser, Namespace
from collections.abc import Iterator
from pathlib import Path
from typing import BinaryIO

from . import check, gen
from .lock import Lock
from .project import FORMAT_NAMES, Project
from .report import BUILD, MISSING, USAGE, Report, Stop, t

VOLUND = Path(__file__).resolve().parents[2]
CMAKE = (3, 21)  # いちばん古くてもよい CMake（docs/spec.md 22 章）
SUFFIXES = {"clap": ".clap", "vst3": ".vst3", "au": ".component"}
MAX_ERRORS = 20  # コンパイルエラーは、最初のもの以外は巻き添えのことが多い


def options(parser: ArgumentParser) -> None:
    parser.add_argument("--format", nargs="+", choices=FORMAT_NAMES, help=t("この形式だけ作る", "build only these formats"))
    parser.add_argument("--debug", action="store_true", help=t("デバッグ用に作る。build/debug/ に置く", "build for debugging, into build/debug/"))
    parser.add_argument("--clean", action="store_true", help=t("前に作ったものを消してから作る", "delete earlier results first"))


def run(args: Namespace, report: Report) -> None:
    project, lock = check.inspect(args.root, report)
    report.skipped.clear()  # 検査のほうの「未実施」。ここで知らせるのは、作れない形式だけ
    formats = _formats(project, args.format, report)
    env = environment(report)
    _check_names(args.root, env, report)
    build = args.root / "build"
    try:
        with _alone(build):
            if args.clean:
                _clean(build)
            prepare(project, lock, build / "gen")
            made = _build(project, formats, "Debug" if args.debug else "Release", env, report)
            for fmt, binary in made.items():
                made[fmt] = place(project, lock, fmt, binary, build / "debug" if args.debug else build)
    except OSError as e:
        report.problem("file", t("ファイルを読み書きできない", "cannot read or write a file"), file=e.filename2 or e.filename, why=e.strerror)
        raise Stop(BUILD) from None
    names = {fmt: path.relative_to(args.root).as_posix() for fmt, path in made.items()}
    report.files |= names
    sizes = ", ".join(f"{name} ({_size(made[fmt]) / 1024:.0f} KB)" for fmt, name in names.items())
    report.summary = t(f"作ったもの: {sizes}", f"built {sizes}")


# ---- 形式 --------------------------------------------------------------------


def _cannot(fmt: str) -> str | None:
    """この OS で作れない理由"""
    if fmt == "aax":
        return t("AAX を作る部分は、まだない", "building AAX is not implemented yet")
    if fmt == "au" and sys.platform != "darwin":
        return t("AU は macOS でだけ作れる", "AU can only be built on macOS")
    return None


def _formats(project: Project, asked: list[str] | None, report: Report) -> list[str]:
    """今回作る形式。作れないものは、理由を report に入れて飛ばす"""
    for fmt in asked or ():
        if fmt not in project.formats:
            title = t(f"{fmt} は、この製品の形式に入っていない", f"{fmt} is not one of the formats of this product")
            fix = t(f'[formats] の build に "{fmt}" を足す', f'add "{fmt}" to build in [formats]')
            report.problem("usage", title, file="volund.toml", found=" ".join(project.formats), fix=fix)
            raise Stop(USAGE)
    wanted = dict.fromkeys(asked or project.formats)
    for fmt in wanted:
        if reason := _cannot(fmt):
            report.skip(fmt, reason)
    formats = [fmt for fmt in wanted if _cannot(fmt) is None]
    if not formats:
        report.problem("usage", t("この OS で作れる形式がない", "none of the formats can be built on this system"))
        raise Stop(USAGE)
    return formats


def prepare(project: Project, lock: Lock, folder: Path) -> None:
    """cmake/volund.cmake が読むものを作る"""
    formats = " ".join(fmt for fmt in project.formats if _cannot(fmt) is None)
    _put(folder / "volund.gen.hpp", gen.header(project, lock).encode())
    _put(folder / "formats.cmake", f"set(VOLUND_FORMATS {formats})\n".encode())


def place(project: Project, lock: Lock, fmt: str, binary: Path, folder: Path) -> Path:
    """できたものを、ホストが読む形と名前で folder に置く"""
    out = folder / f"{project.name}{SUFFIXES[fmt]}"
    inside = out
    if sys.platform == "darwin":
        _put(out / "Contents" / "Info.plist", plistlib.dumps(_info(project, lock, fmt)))
        _put(out / "Contents" / "PkgInfo", b"BNDL????")
        inside = out / "Contents" / "MacOS" / project.name
    elif fmt == "vst3" and sys.platform == "win32":
        inside = out / "Contents" / "x86_64-win" / out.name
    elif fmt == "vst3":
        inside = out / "Contents" / f"{platform.machine()}-linux" / f"{project.name}.so"
    _put(inside, binary.read_bytes(), binary.stat().st_mode)
    return out


def _info(project: Project, lock: Lock, fmt: str) -> dict:
    """macOS の Info.plist の中身"""
    info = {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleExecutable": project.name,
        "CFBundleIdentifier": f"{project.id}.{fmt}",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": project.name,
        "CFBundlePackageType": "BNDL",
        "CFBundleShortVersionString": project.version,
        "CFBundleSignature": "????",
        "CFBundleVersion": project.version,
        "NSHighResolutionCapable": True,
    }
    if fmt == "au":
        major, minor, patch = map(min, map(int, project.version.split(".")), (0xFFFF, 0xFF, 0xFF))  # 4 バイトに 3 つを詰める
        info["AudioComponents"] = [
            {
                "name": f"{project.maker_name}: {project.name}",
                "description": project.summary,
                "factoryFunction": "VolundAUFactory",  # cmake/kit/au/generated_entrypoints.hxx
                "type": lock.au_type,
                "subtype": lock.au_subtype,
                "manufacturer": project.maker_code,
                "version": max(1, major << 16 | minor << 8 | patch),
                "sandboxSafe": True,
                "tags": [name.capitalize() for name in project.features],
            }
        ]
    return info


# ---- ファイル ----------------------------------------------------------------


def _put(path: Path, data: bytes, mode: int | None = None) -> None:
    """中身が同じなら触らない。変えるときは、別の名前で書いてから置き換える（ホストが使っている最中のファイルを壊さない）"""
    temporary = path.with_name(f".{path.name}.tmp")
    try:
        if path.is_file() and path.read_bytes() == data:
            return
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary.write_bytes(data)
        if mode is not None:
            temporary.chmod(mode)
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)  # 前の回が、途中で止められて残したものも消す


def _size(path: Path) -> int:
    return sum(p.stat().st_size for p in [path, *path.rglob("*")] if p.is_file())


def _remove(path: Path) -> None:
    if path.is_dir():
        shutil.rmtree(path)
    else:
        path.unlink(missing_ok=True)


def _clean(build: Path) -> None:
    """forge が作ったものを消す。検査の結果などは残す"""
    for name in ("cmake", "gen", "debug", *(f"*{suffix}" for suffix in SUFFIXES.values())):
        for path in build.glob(name):
            _remove(path)


@contextlib.contextmanager
def _alone(build: Path) -> Iterator[None]:
    """同じ製品の forge を 1 つずつ動かす。途中で止められても、OS が鍵を外す"""
    build.mkdir(parents=True, exist_ok=True)
    with (build / ".forge-lock").open("ab") as f:
        os.set_inheritable(f.fileno(), True)  # 自分だけが kill されたら、残った cmake や ninja が終わるまで、次の forge を待たせる
        if sys.platform == "win32":
            import msvcrt

            while True:
                with contextlib.suppress(OSError):  # LK_LOCK は 10 秒であきらめるので、取れるまで繰り返す
                    f.seek(0)
                    msvcrt.locking(f.fileno(), msvcrt.LK_LOCK, 1)
                    break
        else:
            import fcntl

            fcntl.flock(f, fcntl.LOCK_EX)
        yield


# ---- CMake -------------------------------------------------------------------


def _build(project: Project, formats: list[str], config: str, env: dict[str, str], report: Report) -> dict[str, Path]:
    """CMake と ninja を動かして、できたファイルの場所を返す"""
    build = project.root / "build"
    work = build / "cmake" / config.lower()
    configure = ["cmake", "-S", str(project.root), "-B", str(work), "-G", "Ninja", f"-DCMAKE_BUILD_TYPE={config}"]
    configure += [f"-DVOLUND_DIR={VOLUND.as_posix()}", f"-DVOLUND_GEN={(build / 'gen').as_posix()}"]
    ninja = ["ninja", "-C", str(work), *(f"plugin_{fmt}" for fmt in formats)]
    if jobs := env.get("CMAKE_BUILD_PARALLEL_LEVEL"):
        ninja += ["-j", jobs]

    # mark は、work がそのまま使えるしるし。動かす前に消し、最後まで動いたら書く。途中で止められたら残らない
    mark = work / "volund.json"
    now = {"setup": _setup(configure, env), "files": _times(project.root)}
    _no_future(project.root, now["files"], report)
    try:
        before = json.loads(mark.read_bytes())
        mark.unlink()
        ready = before["setup"] == now["setup"] and not _missed(before, now)
    except (FileNotFoundError, ValueError, KeyError):
        ready = False

    log = build / "log" / "forge.log"
    log.parent.mkdir(parents=True, exist_ok=True)
    report.files["log"] = log.relative_to(project.root).as_posix()
    with log.open("w+b", buffering=0) as out:  # 子のプログラムと、書く位置を共有する
        code = _command(ninja, out, env) if ready else BUILD
        if ready and _broken(out):
            ready = False
            out.seek(0)
            out.truncate()
        if not ready:
            _check_cmake(env, report)
            _remove(work)
            ready = _command(configure, out, env) == 0
            code = _command(ninja, out, env) if ready else BUILD
    if ready:
        _put(mark, json.dumps(now | {"end": time.time_ns()}).encode())
    if code != 0:
        _explain(_read(log), project, report)
        raise Stop(BUILD)
    suffix = ".dll" if sys.platform == "win32" else ".so"
    return {fmt: work / f"{fmt}{suffix}" for fmt in formats}


def _broken(out: BinaryIO) -> bool:
    """C++ の誤りでなく、CMake が作ったものが壊れていて止まったか"""
    out.seek(0)
    return re.search(rb"^ninja: error: ", out.read(), re.M) is not None


def _command(command: list[str], out: BinaryIO, env: dict[str, str]) -> int:
    out.write(os.fsencode(f"$ {shlex.join(command)}\n"))
    streams = {"stdin": subprocess.DEVNULL, "stdout": out, "stderr": subprocess.STDOUT}
    with subprocess.Popen(command, env=env, close_fds=False, **streams) as child:  # close_fds は、_alone の鍵を渡すため
        try:
            return child.wait()
        except KeyboardInterrupt:
            if sys.platform != "win32":  # 端末の Ctrl+C は子にも届くが、kill は自分にしか届かない
                child.send_signal(signal.SIGINT)
            child.wait()
            raise


def _setup(configure: list[str], env: dict[str, str]) -> dict:
    """変わったら、CMake からやり直すもの"""
    names = ["CXX", "CXXFLAGS", "LDFLAGS", "SDKROOT", "DEVELOPER_DIR", "VOLUND_CACHE"]
    names += [name for name in env if name.startswith("CMAKE_") and name != "CMAKE_BUILD_PARALLEL_LEVEL"]
    tools = [shutil.which(name, path=env["PATH"]) for name in ("cmake", "ninja")] + [_compiler(env)]
    stats = {tool: os.stat(tool) for tool in tools}
    return {
        "command": configure,
        "env": {name: env[name] for name in names if name in env},
        "tools": {tool: [s.st_mtime_ns, s.st_size] for tool, s in stats.items()},
    }


def _times(root: Path) -> dict[str, int]:
    """ビルドに使うファイルの更新時刻"""
    paths = [str(root / "CMakeLists.txt")]
    for top in (root / "src", root / "build" / "gen", *(VOLUND / name for name in ("cmake", "include", "src", "third_party"))):
        paths += (os.path.join(folder, name) for folder, _, names in check.walk_links(top) for name in names)
    times = {}
    for path in paths:
        with contextlib.suppress(FileNotFoundError):  # 数えている間に消えた（エディタの一時ファイルなど）
            times[path] = os.stat(path).st_mtime_ns
    return times


def _no_future(root: Path, times: dict[str, int], report: Report) -> None:
    """日付が未来のファイルを、今の日付に直す。ninja が、いつまでも「変わった」と見て、終わらなくなるため"""
    late = [path for path, when in times.items() if when > time.time_ns() + 10 * 10**9]  # 10 秒までなら、待てば済む
    for path in late:
        os.utime(path)
        times[path] = os.stat(path).st_mtime_ns
    if late:
        first = Path(late[0])
        first = first.relative_to(root) if first.is_relative_to(root) else first
        title = t(f"日付が未来のファイルが {len(late)} 個あったので、今の日付に直した", f"{len(late)} file(s) were dated in the future; set to now")
        fix = t("何度も出るなら、PC の時計を合わせる", "if this keeps coming back, set the clock of this computer")
        report.problem("file", title, severity="warning", file=first, fix=fix)


def _missed(before: dict, now: dict) -> bool:
    """ninja が気付けない変更があるか。日付の古いファイルに差し替えたときと、ビルドの途中で保存したとき"""
    return any(time != before["files"].get(path, time) and time <= before["end"] for path, time in now["files"].items())


# ---- 道具 --------------------------------------------------------------------

INSTALL = {
    "linux": {
        "cmake": ("Ubuntu と Debian なら: sudo apt install cmake", "on Ubuntu or Debian: sudo apt install cmake"),
        "ninja": ("Ubuntu と Debian なら: sudo apt install ninja-build", "on Ubuntu or Debian: sudo apt install ninja-build"),
        "C++": ("Ubuntu と Debian なら: sudo apt install g++", "on Ubuntu or Debian: sudo apt install g++"),
    },
    "darwin": {
        "cmake": ("brew install cmake",) * 2,
        "ninja": ("brew install ninja",) * 2,
        "C++": ("xcode-select --install",) * 2,
    },
    "win32": dict.fromkeys(
        ("cmake", "ninja", "C++"),
        (
            "Visual Studio Installer で「C++ によるデスクトップ開発」を入れる（CMake と ninja も入る）",
            'add "Desktop development with C++" in the Visual Studio Installer (it brings CMake and ninja too)',
        ),
    ),
}


def _compiler(env: dict[str, str]) -> str | None:
    """CXX が指すもの。空白のあるパスも、「ccache g++」のような書き方もある"""
    cxx = env.get("CXX", "")
    found = (shutil.which(name, path=env["PATH"]) for name in (cxx, *cxx.split()[:1]))
    return next(filter(None, found), None)


def environment(report: Report) -> dict[str, str]:
    """ビルドに使う環境変数。足りない道具があれば、入れ方を出して止める"""
    env = {"PATH": os.defpath, **os.environ}
    env |= {"LC_ALL": "C", "VSLANG": "1033", "CLICOLOR_FORCE": "0"}  # エラーの文を読み取るので、英語で、色なしで出させる
    candidates = ("c++", "g++", "clang++")
    if sys.platform == "win32":
        candidates = ("cl",)
        _visual_studio(env)
    found = [name for name in candidates if shutil.which(name, path=env["PATH"])]
    if sys.platform == "darwin" and subprocess.run(["xcode-select", "-p"], capture_output=True).returncode != 0:
        found = []  # /usr/bin/c++ はいつもあるが、中身は「入れてください」と出すだけ
    if not env.get("CXX") and found:
        env["CXX"] = found[0]
    missing = [name for name in ("cmake", "ninja") if shutil.which(name, path=env["PATH"]) is None]
    if _compiler(env) is None:
        missing.append("C++")
    for name in missing:
        title = t(f"{name} がない", f"{name} not found") if name != "C++" else t("C++ のコンパイラがない", "no C++ compiler found")
        report.problem("tool", title, found=env.get("CXX") if name == "C++" else None, fix=t(*INSTALL.get(sys.platform, INSTALL["linux"])[name]))
    if missing:
        report.summary = t(f"足りない道具がある: {', '.join(missing)}", f"missing tools: {', '.join(missing)}")
        raise Stop(MISSING)
    return env


def _check_names(root: Path, env: dict[str, str], report: Report) -> None:
    """CMake が、どう書いても扱えない名前を断る。CMake に渡すと、分かりにくい所で失敗する"""
    paths = [root, VOLUND, Path(env.get("VOLUND_CACHE", ""))]
    for folder, _, files in check.walk_links(root / "src"):
        paths += (Path(folder, file).relative_to(root) for file in files if file.endswith(".cpp"))
    for name in map(Path.as_posix, paths):
        hard = re.search(r'["\\;|<>\n]|\$\w*\{', name)
        if hard or name.count("[") != name.count("]"):
            sign = hard[0] if hard else t("[ と ] の数が違う", "unpaired [ or ]")
            title = t("フォルダかファイルの名前を、CMake が扱えない", "CMake cannot handle this folder or file name")
            fix = t('名前を変える。使えないのは " \\ ; | < > ${ と改行、数の合わない [ ]', 'rename it. Not usable: " \\ ; | < > ${, a line break, unpaired [ ]')
            report.problem("usage", title, file=name, found=sign, fix=fix)
            raise Stop(USAGE)


def _check_cmake(env: dict[str, str], report: Report) -> None:
    told = subprocess.run(["cmake", "--version"], capture_output=True, encoding="utf-8", env=env).stdout
    version = re.search(r"\d+(\.\d+)+", told)
    if version and tuple(map(int, version[0].split(".")[:2])) >= CMAKE:
        return
    report.summary = t("CMake が古い", "CMake is too old")
    oldest = ".".join(map(str, CMAKE))
    report.problem("tool", report.summary, found=told.partition("\n")[0], expected=t(f"{oldest} 以上", f"{oldest} or newer"), fix="https://cmake.org/download/")
    raise Stop(MISSING)


def _visual_studio(env: dict[str, str]) -> None:
    """開発者用の端末でなくても cl を使えるように、Visual Studio の環境変数を足す"""
    if shutil.which("cl", path=env["PATH"]):
        return
    programs = Path(env.get("PROGRAMFILES(X86)", r"C:\Program Files (x86)"))
    query = [programs / "Microsoft Visual Studio" / "Installer" / "vswhere.exe", "-latest", "-products", "*", "-utf8"]
    query += ["-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"]
    with contextlib.suppress(FileNotFoundError):
        where = subprocess.run(query, capture_output=True, encoding="utf-8").stdout.strip()
        batch = Path(where) / "VC" / "Auxiliary" / "Build" / "vcvars64.bat"
        done = subprocess.run(f'cmd /d /u /s /c "call "{batch}" >nul && set"', capture_output=True, env=env)  # /u は、set に UTF-16 で書かせる
        for line in done.stdout.decode("utf-16-le").splitlines():
            name, equal, value = line.partition("=")
            if equal and name:
                env[name.upper()] = value
        os.environ["PATH"] = env["PATH"]  # Windows は、子のプログラムを、渡した env でなく自分の PATH から探す


# ---- エラーの読み取り ----------------------------------------------------------

# 「ファイル:行:列: error: 文」（GCC・Clang）と「ファイル(行): error C1234: 文」（MSVC）
_PLACE = re.compile(
    r"(?P<file>[^\s(].*?)(?::(?P<line>\d+):(?:\d+:)?|\((?P<row>\d+)(?:,\d+)?\)\s*:)\s+"
    r"(?:(?P<kind>(?:fatal )?error|warning|note)(?: [A-Z]+\d+)?:\s+)?(?P<text>.*)"
)
# ヘッダーの中のエラーに添えて、使った場所を指す行
_USED = re.compile(r"required (from|by) |in expansion of macro|requested here|see reference to|being compiled")
_LOST = re.compile(r"undefined (?:reference to|symbol).*|unresolved external symbol.*|\".*\", referenced from:")
_TWICE = re.compile(r"multiple definition of.*|duplicate symbol.*|\".*\"[^\"]* already defined in.*")
_CMAKE = re.compile(r"^CMake Error(?: at (?P<file>.+?):(?P<line>\d+).*)?:(?P<text>.*\n(?:\n|  .*\n)*)", re.M)


def _read(log: Path) -> str:
    raw = log.read_bytes()
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:  # MSVC は、その PC の文字コードで書く
        return raw.decode(locale.getencoding(), "replace")


def compile_errors(text: str, root: Path) -> list[tuple[str, int, str]]:
    """(ファイル, 行, 文)。製品の外のヘッダーで起きたものは、それを使った製品の行にする"""

    @functools.cache
    def inside(file: str) -> str | None:
        with contextlib.suppress(ValueError):
            return Path(file).resolve().relative_to(root).as_posix()

    errors: list[list] = []
    user = waiting = None
    for m in filter(None, map(_PLACE.match, text.splitlines())):
        kind, line = m["kind"], int(m["line"] or m["row"])
        own = inside(m["file"])
        place = [own or m["file"], line]
        if kind is None or kind == "note":
            if own is None or not _USED.search(m["text"]):
                continue
            if waiting is not None:  # Clang と MSVC は、エラーのあとに書く
                waiting[:2] = place
                waiting = None
            elif kind is None and user is None:  # GCC は、エラーの前に書く
                user = place
            continue
        waiting = None
        if kind != "warning":
            errors.append([*(user if own is None and user else place), m["text"]])
            if own is None and user is None:
                waiting = errors[-1]
        user = None
    return list(dict.fromkeys(map(tuple, errors)))


def _explain(text: str, project: Project, report: Report) -> None:
    """失敗の理由を report に入れる"""
    log, root = report.files["log"], project.root
    errors = compile_errors(text, root)
    for file, line, message in errors[:MAX_ERRORS]:
        report.problem("compile", message, file=file, line=line)
    for m in _CMAKE.finditer(text):
        own = m["file"] is not None and (root / m["file"]).resolve().is_relative_to(root)
        report.problem("cmake", " ".join(m["text"].split()), **({"file": m["file"], "line": int(m["line"])} if own else {}))
    if report.ok:
        _explain_link(text, project, report)
    if report.ok:
        lines = [line for line in text.splitlines() if line.strip() and not line.startswith(("$ ", "ninja: Entering"))]
        report.problem("build", t("ビルドの途中で失敗した", "the build stopped"), found="\n".join(lines[-5:]))
    if errors:
        report.summary = t(f"コンパイルエラー {len(errors)} 件。全文は {log}", f"{len(errors)} compile error(s); see {log}")
    else:
        report.summary = t(f"ビルドに失敗した。全文は {log}", f"the build failed; see {log}")


def _explain_link(text: str, project: Project, report: Report) -> None:
    call = f"VOLUND_PLUGIN({project.cls})"
    fix = t(f"src/ の C++ のどこか 1 か所にだけ書く: {call}", f"write it once in src/: {call}")
    lost, twice = (dict.fromkeys(form.findall(text)) for form in (_LOST, _TWICE))
    if any("volund::detail::product(" in found for found in lost):
        report.problem("link", t("VOLUND_PLUGIN がない", "VOLUND_PLUGIN is missing"), fix=fix)
    elif any("volund::detail::product(" in found for found in twice):
        report.problem("link", t("VOLUND_PLUGIN が 2 つ以上ある", "VOLUND_PLUGIN appears more than once"), fix=fix)
    else:
        for found in [*lost, *twice][:MAX_ERRORS]:
            report.problem("link", found)


# ---- CMake から呼ばれる口 ------------------------------------------------------


def _from_cmake(task: str, root: str, *rest: str) -> int:
    """prepare <製品> <置き場> か、place <製品> <形式> <できたファイル> <置き場>"""
    report = Report("forge")
    try:
        project, lock = check.inspect(Path(root), report)
        if task == "prepare":
            prepare(project, lock, Path(rest[0]))
        else:
            place(project, lock, rest[0], Path(rest[1]), Path(rest[2]))
    except Stop as stop:
        report.code = stop.code
        report.skipped.clear()
        report.show(as_json=False, quiet=False, log=Path(root, "build", "log", "forge.txt"))
    return report.code


if __name__ == "__main__":
    sys.exit(_from_cmake(*sys.argv[1:]))
