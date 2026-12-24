"""volund forge：つまみのコードを作り、cargo でビルドして、build/ に置く（docs/spec.md 13 章）"""

from __future__ import annotations

import contextlib
import json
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
import tomllib
from argparse import ArgumentParser, Namespace
from collections.abc import Iterator
from pathlib import Path

from . import check, gen
from .lock import Lock
from .project import FORMAT_NAMES, Project
from .report import BUILD, MISSING, USAGE, Report, Stop, t

VOLUND = Path(__file__).resolve().parents[2]
SUFFIXES = {"clap": ".clap", "vst3": ".vst3"}
LIBRARY = {"win32": ".dll", "darwin": ".dylib"}.get(sys.platform, ".so")
INSIDE = "/volund"  # できるものの中での、VOLUND の置き場所の名前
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
    build = args.root / "build"
    try:
        with _alone(build):
            if args.clean:
                _clean(build)
            _prepare(project, lock)
            binary = _build(project, args.debug, env, report)
            made = {fmt: _place(project, fmt, binary, build / "debug" if args.debug else build) for fmt in formats}
    except OSError as e:
        report.problem("file", t("ファイルを読み書きできない", "cannot read or write a file"), file=e.filename2 or e.filename, why=e.strerror)
        raise Stop(BUILD) from None
    names = {fmt: path.relative_to(args.root).as_posix() for fmt, path in made.items()}
    report.files |= names
    sizes = ", ".join(f"{name} ({len(binary) / 1024:.0f} KB)" for name in names.values())
    report.summary = t(f"作ったもの: {sizes}", f"built {sizes}")


# ---- 形式 --------------------------------------------------------------------


def _cannot(fmt: str) -> str | None:
    """まだ作れない理由"""
    name = fmt.upper()
    return None if fmt in SUFFIXES else t(f"{name} を作る部分は、まだない", f"building {name} is not implemented yet")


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
        report.problem("usage", t("作れる形式がない", "none of the formats can be built"))
        raise Stop(USAGE)
    return formats


def _place(project: Project, fmt: str, binary: bytes, folder: Path) -> Path:
    """できたものを、ホストが読む形と名前で folder に置く。中身は、どの形式も同じ"""
    out = folder / f"{project.name}{SUFFIXES[fmt]}"
    inside = out
    if sys.platform == "darwin":
        _put(out / "Contents" / "Info.plist", plistlib.dumps(_info(project, fmt)))
        _put(out / "Contents" / "PkgInfo", b"BNDL????")
        inside = out / "Contents" / "MacOS" / project.name
    elif fmt == "vst3" and sys.platform == "win32":
        inside = out / "Contents" / "x86_64-win" / out.name
    elif fmt == "vst3":
        inside = out / "Contents" / f"{platform.machine()}-linux" / f"{project.name}.so"
    _put(inside, binary, 0o755)
    return out


def _info(project: Project, fmt: str) -> dict:
    """macOS の Info.plist の中身"""
    return {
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


def _remove(path: Path) -> None:
    if path.is_dir():
        shutil.rmtree(path)
    else:
        path.unlink(missing_ok=True)


def _clean(build: Path) -> None:
    """forge が作ったものを消す。検査の結果などは残す"""
    for name in ("cargo", "volund", "volund.rs", "debug", *(f"*{suffix}" for suffix in SUFFIXES.values())):
        for path in build.glob(name):
            _remove(path)


@contextlib.contextmanager
def _alone(build: Path) -> Iterator[None]:
    """同じ製品の forge を 1 つずつ動かす。途中で止められても、OS が鍵を外す"""
    build.mkdir(parents=True, exist_ok=True)
    with (build / ".forge-lock").open("ab") as f:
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


# ---- cargo -------------------------------------------------------------------


def _prepare(project: Project, lock: Lock) -> None:
    """製品の Cargo.toml と src/ が読むもの。VOLUND の置き場は PC ごとに違うので、ここで書く"""
    build = project.root / "build"
    _put(build / "volund.rs", gen.code(project, lock).encode())
    about = tomllib.loads((VOLUND / "Cargo.toml").read_text(encoding="utf-8"))["package"]
    lines = [f"{key} = {json.dumps(about[key])}" for key in ("name", "version", "edition", "rust-version")]
    source = json.dumps((VOLUND / "src" / "lib.rs").as_posix(), ensure_ascii=False)
    text = "\n".join(["# volund forge が作った。この PC の VOLUND を指す", "[package]", *lines, "", "[lib]", f"path = {source}"])
    _put(build / "volund" / "Cargo.toml", f"{text}\n".encode())


def _build(project: Project, debug: bool, env: dict[str, str], report: Report) -> bytes:
    """cargo を動かす。戻り値は、できたライブラリの中身"""
    root = project.root
    work = root / "build" / "cargo"
    command = ["build", "--manifest-path", root / "Cargo.toml", "--target-dir", work]
    if not debug:  # この PC の場所や、作った人の名前を、できるものに入れない。どこで作っても同じものになる
        command += ["--release", *_flags("all()", f"--remap-path-prefix={Path.home()}=~", f"--remap-path-prefix={VOLUND}={INSIDE}")]
    if sys.platform == "win32":  # Visual C++ のランタイムを入れていない PC でも動くように
        command += _flags('target_env = "msvc"', "-Ctarget-feature=+crt-static")
    if sys.platform == "linux":  # 中身のない関数を、DAW が開くときでなく、ここで見つける
        command += _flags('target_os = "linux"', "-Clink-arg=-Wl,-z,defs")
    if sys.platform == "darwin":
        env = {"MACOSX_DEPLOYMENT_TARGET": "11.0"} | env
        command += ["--target", "aarch64-apple-darwin", "--target", "x86_64-apple-darwin"]
    _forget_if_missed(work)
    said = compile(command, root, root / "build" / "log" / "forge.log", env, report)
    made = [
        Path(name)
        for line in said
        if line["reason"] == "compiler-artifact" and "cdylib" in line["target"]["crate_types"] and Path(line["manifest_path"]).parent == root
        for name in line["filenames"]
        if name.endswith(LIBRARY)
    ]
    if not made:
        title = t("Cargo.toml が、プラグインの形のライブラリを作らない", "Cargo.toml does not build a library that can be a plug-in")
        report.problem("cargo", title, file="Cargo.toml", fix=t('[lib] に crate-type = ["cdylib"] と書く', 'write crate-type = ["cdylib"] in [lib]'))
        raise Stop(BUILD)
    _remember(work, made)
    if len(made) > 1:  # macOS：2 種類の CPU の分を 1 つにする
        subprocess.run(["lipo", "-create", *made, "-output", work / f"both{LIBRARY}"], check=True)
        made = [work / f"both{LIBRARY}"]
    binary = made[0].read_bytes()
    if b"clap_entry" not in binary:
        fix = t("src/lib.rs の終わりに 1 度だけ書く: volund::plugin!(製品の型);", "write it once at the end of src/lib.rs: volund::plugin!(YourType);")
        report.problem("link", t("volund::plugin! がない", "volund::plugin! is missing"), file="src/lib.rs", fix=fix)
        raise Stop(BUILD)
    return binary


def _flags(when: str, *flags: str) -> list[str]:
    """rustc に渡す設定。利用者の .cargo/config.toml にある設定は、そのまま残る"""
    return ["--config", f"target.'cfg({when})'.rustflags = {json.dumps(flags, ensure_ascii=False)}"]


def compile(command: list, root: Path, log: Path, env: dict[str, str], report: Report) -> list[dict]:
    """cargo で root のものを作る。戻り値は、cargo の知らせの全部。失敗したら、理由を report に入れて止める"""
    log.parent.mkdir(parents=True, exist_ok=True)
    report.files["log"] = log.relative_to(root).as_posix() if log.is_relative_to(root) else str(log)
    with log.open("wb", buffering=0) as out:
        code, printed = _cargo([env["CARGO"], *command, "--message-format", "json"], root, env, out)
        said = [json.loads(line) for line in printed.splitlines() if line.startswith(b"{")]
        told = [line["message"] for line in said if line["reason"] == "compiler-message"]
        out.write("\n".join(message["rendered"] for message in told).encode())
    if code != 0:
        _explain(told, log.read_text(encoding="utf-8", errors="replace"), root, env, report)
    return said


def _cargo(command: list, root: Path, env: dict[str, str], out) -> tuple[int, bytes]:
    """終了コードと、標準出力"""
    out.write(os.fsencode(f"$ {shlex.join(map(str, command))}\n"))
    alone = {} if sys.platform == "win32" else {"start_new_session": True}
    with subprocess.Popen(command, cwd=root, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=out, **alone) as child:
        try:
            printed = child.communicate()[0]
            return child.returncode, printed
        except KeyboardInterrupt:
            if sys.platform == "win32":
                child.terminate()
            else:
                os.killpg(child.pid, signal.SIGTERM)  # cargo が動かした rustc も止める。残ると、次のビルドと同じファイルに書く
            raise


# cargo は、ファイルの日付が前のビルドより新しいかだけを見る。日付の古いファイルに差し替えると気づかないので、
# 使ったファイルの日付を覚えておき、違っていたら最初から作り直す


def _dates(files: Iterator[str]) -> dict[str, int]:
    dates = {}
    for name in files:
        with contextlib.suppress(OSError):
            dates[name] = os.stat(name).st_mtime_ns
    return dates


def _remember(work: Path, made: list[Path]) -> None:
    used = set()
    for library in made:
        with contextlib.suppress(FileNotFoundError):  # 隣に、使ったファイルの一覧がある。空白の前には \ が付く
            listed = library.with_suffix(".d").read_text(encoding="utf-8").partition(": ")[2]
            used.update(name.replace("\\ ", " ") for name in re.split(r"(?<!\\) ", listed.strip()))
    _put(work / "volund.json", json.dumps({"end": time.time_ns(), "files": _dates(iter(used))}).encode())


def _forget_if_missed(work: Path) -> None:
    try:
        before = json.loads((work / "volund.json").read_bytes())
        now = _dates(iter(before["files"]))
        missed = any(date != before["files"][name] and date <= before["end"] for name, date in now.items())
    except FileNotFoundError:
        return
    except (ValueError, KeyError, TypeError):
        missed = True
    if missed:
        _remove(work)


# ---- 道具 --------------------------------------------------------------------

RUSTUP = {
    "win32": (
        "https://rustup.rs の rustup-init.exe を動かす（途中で、Visual Studio の C++ の部品も入れる）",
        "run rustup-init.exe from https://rustup.rs (it also installs the C++ parts of Visual Studio)",
    )
}.get(sys.platform, ("curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh",) * 2)
LINKER = {
    "win32": ("Visual Studio Installer で「C++ によるデスクトップ開発」を入れる", 'add "Desktop development with C++" in the Visual Studio Installer'),
    "darwin": ("xcode-select --install",) * 2,
}.get(sys.platform, ("Ubuntu と Debian なら: sudo apt install gcc", "on Ubuntu or Debian: sudo apt install gcc"))


def environment(report: Report) -> dict[str, str]:
    """ビルドに使う環境変数。CARGO に、cargo の場所を入れる"""
    env = {"PATH": os.defpath, **os.environ, "CARGO_TERM_COLOR": "never"}
    home = Path(env.get("CARGO_HOME") or Path.home() / ".cargo")
    env["PATH"] += f"{os.pathsep}{home / 'bin'}"  # 入れたばかりだと、開いている端末の PATH にはまだない
    cargo = shutil.which(env.get("CARGO") or "cargo", path=env["PATH"])
    if cargo is None:
        report.summary = t("Rust がない", "Rust is not installed")
        report.problem("tool", report.summary, fix=t(*RUSTUP))
        raise Stop(MISSING)
    return env | {"CARGO": cargo}


def _check_rust(root: Path, env: dict[str, str], report: Report) -> None:
    """古い Rust なら、直し方を出して止める"""
    needed = tomllib.loads((VOLUND / "Cargo.toml").read_text(encoding="utf-8"))["package"]["rust-version"]
    told = subprocess.run([env["CARGO"], "--version"], cwd=root, env=env, capture_output=True, encoding="utf-8").stdout.strip()
    version = re.search(r"(\d+)\.(\d+)", told)
    if version and (int(version[1]), int(version[2])) < tuple(map(int, needed.split("."))):
        report.summary = t("Rust が古い", "Rust is too old")
        report.problem("tool", report.summary, found=told, expected=t(f"{needed} 以上", f"{needed} or newer"), fix=f"rustup update  /  {t(*RUSTUP)}")
        raise Stop(MISSING)


# ---- エラーの読み取り ----------------------------------------------------------


def _inside(name: str, root: Path) -> str | None:
    """製品の中のファイルなら、製品のフォルダからの場所。rustc は、いちばん上のワークスペースからの場所で書く"""
    for base in (root, *root.parents):
        if (path := base / name).is_file():
            path = path.resolve()
            return path.relative_to(root).as_posix() if path.is_relative_to(root) else None
    return None


def _spot(message: dict, root: Path) -> tuple[dict, str | None]:
    """エラーの場所。マクロの中なら、製品のコードでそれを使った所"""
    spans = sorted(message["spans"], key=lambda span: not span["is_primary"])
    for span in spans:
        label, at = span["label"], span
        while at is not None:
            if (file := _inside(at["file_name"], root)) is not None:
                return {"file": file, "line": at["line_start"]}, label
            at = at["expansion"] and at["expansion"]["span"]
    if not spans:
        return {}, None
    name = spans[0]["file_name"]
    if name.startswith(f"{INSIDE}/"):
        name = str(VOLUND / name.removeprefix(f"{INSIDE}/"))
    return {"file": name, "line": spans[0]["line_start"]}, spans[0]["label"]


def _advice(message: dict) -> str | None:
    """rustc が勧める直し方"""
    texts = []
    for child in message["children"]:
        if child["level"] == "help" and not re.match("the (trait|following|full) ", child["message"]):  # 直し方でなく、説明
            new = [span["suggested_replacement"].strip() for span in child["spans"] if (span["suggested_replacement"] or "").strip()]
            texts.append(child["message"] + (f": {' … '.join(new)}" if new else ""))
    return "\n".join(texts) or None


def _explain(told: list[dict], text: str, root: Path, env: dict[str, str], report: Report) -> None:
    """失敗の理由を report に入れて、止める"""
    log = report.files["log"]
    errors = {}  # マクロの中の 2 か所で使っていると、同じものが 2 つ出る
    for m in told:
        if m["level"].startswith("error") and not m["message"].startswith("aborting due to"):
            place, label = _spot(m, root)
            errors.setdefault((m["message"], *place.values()), (m, place, label))
    if not errors:
        _check_rust(root, env, report)
        # cargo 自身の失敗。「error: 」から始まる段落に、理由が書いてある
        why = re.findall(r"^error: (.+(?:\n(?!error: |warning: ).*)*)", text, re.M)
        for title, _, rest in (paragraph.partition("\n") for paragraph in why or [t("ビルドの途中で失敗した", "the build stopped")]):
            at = re.search(r"--> (.+):(\d+):\d+", rest)
            place = {"file": _inside(at[1], root) or at[1], "line": int(at[2])} if at else {}
            report.problem("cargo", title, **place, found=rest.strip() or None)
        report.summary = t(f"ビルドに失敗した。全文は {log}", f"the build failed; see {log}")
        raise Stop(BUILD)
    for m, place, label in list(errors.values())[:MAX_ERRORS]:
        title = m["message"]
        if re.fullmatch(r"linker `.+` not found", title):
            report.summary = t("プログラムをつなぐ道具（リンカー）がない", "no linker found")
            report.problem("tool", report.summary, found=title, fix=t(*LINKER))
            raise Stop(MISSING)
        if title.startswith("linking with "):
            lines = [line.strip() for child in m["children"] for line in child["message"].splitlines() if '" "' not in line]  # 動かしたコマンドは除く
            lost = dict.fromkeys(line for line in lines if re.search("undefined|unresolved|duplicate", line, re.I))
            for line in list(lost)[:MAX_ERRORS]:
                report.problem("link", line)
            if not lost:
                report.problem("link", title, found="\n".join(filter(None, lines[-5:])))
        else:
            code = f" [{m['code']['code']}]" if m["code"] else ""
            report.problem("compile", title + code, **place, why=label, fix=_advice(m))
    report.summary = t(f"コンパイルエラー {len(errors)} 件。全文は {log}", f"{len(errors)} compile error(s); see {log}")
    raise Stop(BUILD)
