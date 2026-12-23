"""volund temper：できあがったプラグインを検査する（docs/spec.md 15 章）

検査の中身は、temper/ の C++ の小さなホスト（volund-temper）。ここは、それを項目ごとに別のプロセスで動かして、結果をまとめる。
"""

from __future__ import annotations

import contextlib
import hashlib
import json
import os
import platform
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import textwrap
from argparse import ArgumentParser, Namespace
from collections.abc import Collection, Iterable, Mapping
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from . import check, forge
from .lock import Lock
from .project import Project
from .report import BUILD, MISSING, USAGE, Report, Stop, t

CODES = tuple(f"{kind}{n:02}" for kind, count in zip("CSPRUF", (7, 18, 6, 5, 6, 5)) for n in range(1, count + 1))
QUICK = (*check.CODES, "S01", "S03", "S06", "S15", "S16", "P02", "P03", "R01", "U01", "U02", "F01")
RATES = (48000, 44100, 88200, 96000, 176400, 192000)  # S02 のほかの項目は、先頭のレートで見る。S02 は、いちばん後ろのレートの音を、その半分のレートの音と比べる

# volund-temper が見る項目。SOUND は、S02 で全部のレートでも見る
SOUND = tuple("S01 S03 S04 S05 S06 S07 S08 S09 S10 S11 S12 S13 S16 S17 S18 P01 P02 P03 P06".split())
HOST = (*SOUND, "R01", "R05")
TIMED = ("S07", "S11")  # 時間を測るので、ほかの項目と同時に動かさない
NUMERIC = tuple("S01 S02 S03 S04 S05 S07 S08 S09 S10 S11 S13 S16 S17 S18 P01 P02 R01 R05 F01 F02".split())  # 基準が 1 つの数の項目

NAMES = {"clap": "CLAP", "vst3": "VST3"}
VALIDATORS = {"F01": "clap", "F02": "vst3"}
PATIENCE = 600  # 1 項目がこの秒数で終わらなければ打ち切る

# つまみが Bypass だけだと、clap-validator はいつも今と同じ値を送り、「変わらない」と言う。どんな製品でも落ちるので、数えない
NEEDS_KNOBS = {"param-set-events", "param-set-no-cookies"}

_CHECK = ("この検査を、まだ作っていない", "this check is not implemented yet")
_WINDOW = ("画面を、まだ作っていない", "the window is not implemented yet")
_AAX = ("AAX を作る部分は、まだない", "building AAX is not implemented yet")
NOT_YET = {
    **dict.fromkeys(("P04", "P05", "R02", "R03", "R04"), _CHECK),
    **dict.fromkeys(("U01", "U02", "U03", "U04", "U05", "U06"), _WINDOW),
    **dict.fromkeys(("F04", "F05"), _AAX),
    "S14": ("前のバージョンの音を記録する --record を、まだ作っていない", "--record, which keeps the sound of the previous version, is not implemented yet"),
    "S15": ("録音スイッチを、まだ作っていない", "the recording switch is not implemented yet"),
    "F03": _CHECK if sys.platform == "darwin" else ("auval は macOS にしかない", "auval exists only on macOS"),
}


def options(parser: ArgumentParser) -> None:
    some = parser.add_mutually_exclusive_group()
    some.add_argument("--quick", action="store_true", help=t("60 秒以内で終わる項目だけ", "only the checks that finish within 60 seconds"))
    some.add_argument("--only", metavar="S01,R03", help=t("この番号の項目だけ", "only these checks"))
    parser.add_argument("--record", action="store_true", help=t("今の音と保存データを記録する（まだ使えない）", "record the current sound and saved data (not available yet)"))


def run(args: Namespace, report: Report) -> None:
    if args.record:
        report.problem("usage", t("--record は、まだ作っていない", "--record is not implemented yet"))
        raise Stop(USAGE)
    codes = QUICK if args.quick else CODES if args.only is None else _only(args.only, report)
    try:
        project, lock = check.inspect(args.root, report)
    except Stop:
        report.summary += t("。直すまで、プラグインの検査はしない", "; the plug-in is not tested until they are fixed")
        raise
    report.skip("C04", t("ほかの製品との重なりは、volund check --all <フォルダ> で調べる", "use volund check --all <folder> to look for clashes with other products"))
    report.skipped = [s for s in report.skipped if s["code"] in codes]
    limits = _allowed(project, report)

    results = []
    if not set(codes) <= set(check.CODES):
        results = inspect(_built(project, report), codes, report, limits=limits, knobs=_knobs(project, lock), only_bypass=len(project.params) == 1)
    report.summary = _summary(codes, report)
    _write(args.root, results, report)


# ---- 何を検査するか ------------------------------------------------------------


def _only(text: str, report: Report) -> tuple[str, ...]:
    codes = tuple(dict.fromkeys(word.strip().upper() for word in text.split(",")))
    unknown = [code for code in codes if code not in CODES]
    if unknown:
        title = t(f"知らない番号：{'、'.join(unknown)}", f"unknown check: {', '.join(unknown)}")
        report.problem("usage", title, expected=t("C01〜C07、S01〜S18、P01〜P06、R01〜R05、U01〜U06、F01〜F05", "C01-C07, S01-S18, P01-P06, R01-R05, U01-U06, F01-F05"))
        raise Stop(USAGE)
    return codes


def _allowed(project: Project, report: Report) -> dict[str, float]:
    """製品がゆるめた基準（temper.allow）。必ず結果に載せる"""
    limits = {}
    for entry in project.raw.get("temper", {}).get("allow", []):
        code, value = entry["check"], entry["value"]
        report.relaxed.append({"code": code, "value": value, "reason": entry["reason"]})
        if code not in NUMERIC or isinstance(value, str):
            title = t(f"{code} の基準は、{value!r} にゆるめられない", f"the limit of {code} cannot be relaxed to {value!r}")
            expected = t(f"{'・'.join(NUMERIC)} のどれかに、数を書く", f"a number, for one of {', '.join(NUMERIC)}")
            report.problem("usage", title, file="volund.toml", expected=expected)
            raise Stop(USAGE)
        limits[code] = value
    return limits


def _built(project: Project, report: Report) -> dict[str, Path]:
    """build/ にあるプラグイン。形式 → ファイル"""
    files = {fmt: project.root / "build" / f"{project.name}{forge.SUFFIXES[fmt]}" for fmt in NAMES if fmt in project.formats}
    made = {fmt: file for fmt, file in files.items() if file.exists()}
    if not made:
        report.summary = t("検査するプラグインが、build/ にない", "there is no plug-in to test in build/")
        report.problem("usage", report.summary, expected=" ".join(f"build/{file.name}" for file in files.values()) or "clap / vst3", fix="volund forge")
        raise Stop(USAGE)
    for fmt in files.keys() - made.keys():
        report.skip(fmt, t(f"build/{files[fmt].name} がないので、この形式は検査していない", f"this format was not tested because build/{files[fmt].name} does not exist"))
    return made


def _knobs(project: Project, lock: Lock) -> list[str]:
    """volund-temper に教える、共通の枠のつまみの番号"""
    frame = {p.id: str(lock.numbers[p.id]) for p in project.params if p.frame}
    mix = ["--mix", frame["volund.mix"]] if "volund.mix" in frame else []
    return ["--frame", ",".join(frame.values()), *mix]


# ---- 検査する ------------------------------------------------------------------


def inspect(
    files: Mapping[str, Path], codes: Collection[str], report: Report, *, limits: Mapping[str, float], knobs: Iterable[str], only_bypass: bool = False
) -> list[dict]:
    """files のプラグインを検査し、合わない所を report に入れる。戻り値は、動かした検査の結果の全部"""
    needed = [code for code in HOST if code in codes or (code in SOUND and "S02" in codes)]
    results = _measure(_host(report), files, needed, "S02" in codes, limits, knobs) if needed else []
    closed = {r["format"]: r for r in results if r["code"] == "open" and r["state"] == "failed"}
    for code, fmt in VALIDATORS.items():
        if code in codes and fmt in files and fmt not in closed:
            results.append({"code": code, "format": fmt} | _validate(fmt, files[fmt], limits.get(code, 0), NEEDS_KNOBS if only_bypass else ()))

    for code in CODES:
        fmt = VALIDATORS.get(code)
        if fmt in closed:  # この形式では、ほかの項目を見られない。頼まれていなくても知らせる
            _tell(report, code, [closed[fmt]])
        elif code not in codes:
            continue
        elif code in NOT_YET:
            report.skip(code, t(*NOT_YET[code]))
        elif code == "S02":
            _tell_rates(report, codes, results, closed)
        elif fmt is not None and fmt not in files:
            report.skip(code, t(f"{NAMES[fmt]} のプラグインがない", f"there is no {NAMES[fmt]} plug-in"))
        elif fmt is not None or code in HOST:
            _tell(report, code, [r for r in results if r["code"] == code and r.get("rate", RATES[0]) == RATES[0]], closed)
    return results


def _measure(host: Path, files: Mapping[str, Path], needed: list[str], every_rate: bool, limits: Mapping[str, float], knobs: Iterable[str]) -> list[dict]:
    """volund-temper の結果。先に開けるかを見て、開けない形式では何も測らない"""

    def ask(job: tuple[str, str, int]) -> dict:
        code, fmt, rate = job
        limit = ("--limit", str(limits[code])) if code in limits else ()
        return {"code": code, "format": fmt, "rate": rate} | _ask([host, files[fmt], code, "--rate", str(rate), "--lang", t("ja", "en"), *knobs, *limit])

    def ask_all(jobs: list[tuple[str, str, int]]) -> list[dict]:
        done = list(pool.map(ask, [job for job in jobs if job[0] not in TIMED]))
        return done + [ask(job) for job in jobs if job[0] in TIMED]

    first, *others = RATES
    pool = ThreadPoolExecutor(max(1, (os.cpu_count() or 2) // 2))
    try:
        results = ask_all([("open", fmt, first) for fmt in files])
        opened = [r["format"] for r in results if r["state"] != "failed"]
        results += ask_all([(code, fmt, first) for code in needed for fmt in opened])
        if every_rate:  # 先頭のレートでだめなものは、ほかのレートで見ても同じことしか分からない
            good = [(r["code"], r["format"]) for r in results if r["code"] in SOUND and r["state"] != "failed"]
            jobs = [(code, fmt, rate) for rate in others for code, fmt in good]
            broken = {r["format"] for r in results if r["code"] in SOUND and r["state"] == "failed"}
            jobs += [("S02", fmt, others[-1]) for fmt in opened if fmt not in broken]
            results += ask_all(jobs)
        return results
    finally:
        pool.shutdown(cancel_futures=True)


def _run(command: list) -> tuple[str, str]:
    """道具を動かす。戻り値は（標準出力, 失敗のしかた）。失敗がなければ、後ろは空"""
    try:
        done = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace", timeout=PATIENCE)
    except subprocess.TimeoutExpired:
        return "", t(f"{PATIENCE} 秒たっても終わらない", f"no end after {PATIENCE} seconds")
    if done.returncode == 0:
        return done.stdout, ""
    how = signal.Signals(-done.returncode).name if done.returncode < 0 else t(f"終了コード {done.returncode:#x}", f"exit code {done.returncode:#x}")
    last = done.stderr.strip().splitlines()[-1:]  # assert の文など
    return done.stdout, t(f"{how}（{last[0]}）", f"{how} ({last[0]})") if last else how


def _ask(command: list) -> dict:
    """volund-temper に 1 項目を聞く。落ちたら、それも不合格の結果にする"""
    out, failure = _run(command)
    at = out.rfind('{"code":')  # その前に、プラグインが何か書いていることがある
    if at >= 0 and not failure:
        return json.JSONDecoder().raw_decode(out, at)[0]
    failure = failure or t("結果を出さずに終わった", "it ended without a result")
    found = failure if at < 0 else t(f"{failure}。検査のあと、閉じるとき", f"{failure}, while closing after the check")
    return {"state": "failed", "title": t("検査が最後まで動かない", "The check does not run to the end"), "found": found, "expected": t("落ちない", "no crash")}


def _validate(fmt: str, file: Path, limit: float, excused: Collection[str]) -> dict:
    """F01・F02：公式の検査道具。excused は、落ちても数えない試験"""
    variable, name = f"VOLUND_{NAMES[fmt]}_VALIDATOR", f"{fmt}-validator"
    tool = shutil.which(os.environ.get(variable) or name)
    if tool is None:
        return {"state": "skipped", "title": t(f"{name} がない。環境変数 {variable} で場所を指定できる", f"{name} not found; {variable} can point to it")}
    out, failure = _run([tool, *(("validate", "--json") if fmt == "clap" else ()), file])
    try:
        failures = (_clap_failures if fmt == "clap" else _vst3_failures)(out)
        if failure and not failures:
            raise ValueError(failure)
    except (ValueError, KeyError, TypeError):
        found = failure or t("知らない形の結果", "an unknown form of result")
        return {"state": "failed", "title": t(f"{name} の結果を読み取れない", f"cannot read the result of {name}"), "found": found, "expected": t("最後まで動く", "a run to the end")}
    counted = [(name, why) for name, why in failures if name not in excused]
    missed, failures = len(failures) - len(counted), counted
    found = t(f"不合格 {len(failures)}", f"{len(failures)} failed")
    if missed:
        found += t(f"、数えないもの {missed}（つまみが Bypass だけなので）", f", {missed} not counted (Bypass is the only parameter)")
    if len(failures) <= limit:
        return {"state": "passed", "measured": found}
    listed = ", ".join(name for name, _ in failures[:5]) + (", …" if len(failures) > 5 else "")
    why = textwrap.shorten(failures[0][1], 300, placeholder=" …")
    title = t(f"{name} に合格しない", f"{name} does not pass")
    return {"state": "failed", "title": title, "found": t(f"{found}（{listed}）", f"{found} ({listed})"), "expected": t(f"不合格 {limit:g}", f"{limit:g} failed"), "why": why}


def _clap_failures(out: str) -> list[tuple[str, str]]:
    """不合格の（名前, 理由）"""
    failures = []
    for result in json.loads(out)["results"]:
        if result["status"]["code"] not in ("success", "skipped", "warning"):
            (test,) = result["test"].values()
            failures.append((test["test"], str(result["status"]["details"])))
    return failures


def _vst3_failures(out: str) -> list[tuple[str, str]]:
    """不合格の（名前, 理由）。[名前]、文、[Succeeded] か [XXXXXXX Failed]、の順に並んでいる"""
    failures, name, why = [], "", ""
    for line in out.splitlines():
        if line == "[XXXXXXX Failed]":
            failures.append((name, why))
        elif m := re.fullmatch(r"\[(.+)\]", line):
            name, why = m[1], ""
        elif line.startswith("ERROR:") and not why:
            why = line.removeprefix("ERROR:").strip()
    (count,) = re.findall(r"^Result: \d+ tests passed, (\d+) tests failed", out, re.M)
    if int(count) != len(failures):
        raise ValueError(count)
    return failures


# ---- 結果をまとめる ------------------------------------------------------------


def _tell(report: Report, code: str, results: list[dict], closed: Iterable[str] = ()) -> None:
    """1 項目の、形式ごとの結果を 1 つにする。1 つでもだめなら不合格、見られなかった形式があれば未実施"""
    bad: dict[str, list[dict]] = {}
    for r in results:
        if r["state"] == "failed":
            bad.setdefault(r["title"], []).append(r)
    for title, rows in bad.items():
        found: dict[str, list[str]] = {}
        for r in rows:
            found.setdefault(r["found"], []).append(NAMES[r["format"]])
        texts = " / ".join(f"{t('・', ', ').join(names)}: {text}" for text, names in found.items())
        report.problem(code, title, found=texts, expected=rows[0]["expected"], why=rows[0].get("why"))
    reasons = [r["title"] for r in results if r["state"] == "skipped"]
    reasons += [t(f"{NAMES[fmt]} のプラグインを開けない", f"the {NAMES[fmt]} plug-in cannot be opened") for fmt in closed]
    if reasons and not bad:
        report.skip(code, " / ".join(dict.fromkeys(reasons)))


def _tell_rates(report: Report, codes: Collection[str], results: list[dict], closed: Iterable[str]) -> None:
    """S02。先頭のレートでだめな項目は、その番号のほうで知らせるので、ここでは数えない（頼まれていない項目なら、ここで知らせる）"""
    failed = [r for r in results if r["code"] in (*SOUND, "S02") and r["state"] == "failed"]
    bad: dict[str, list[dict]] = {}
    for r in failed:
        if r["rate"] != RATES[0] or r["code"] not in codes:
            bad.setdefault(r["code"], []).append(r)
    if bad:
        texts = []
        for code, rows in bad.items():
            rates = [*dict.fromkeys(str(r["rate"]) for r in rows)]
            where = "" if code == "S02" else t(f"{code}（{'・'.join(rates)} Hz）", f"{code} ({', '.join(rates)} Hz)") + ": "
            texts.append(where + rows[0]["found"])
        title = t("サンプルレートによって、音が変わるか、検査に落ちる", "The sound changes or a check fails at some sample rates")
        report.problem("S02", title, found=" / ".join(texts), expected=t(f"{len(RATES)} つのレートの全部で S と P に合格し、同じ音になる", f"S and P pass at all {len(RATES)} rates, with the same sound"))
    elif failed:
        first = dict.fromkeys(r["code"] for r in failed)
        report.skip("S02", t(f"先に {'・'.join(first)} を直す。{RATES[0]} Hz で不合格なので、ほかのレートで見ていない", f"fix {', '.join(first)} first; they fail at {RATES[0]} Hz, so the other rates were not tested"))
    else:
        _tell(report, "S02", [], closed)


def _summary(codes: Collection[str], report: Report) -> str:
    failed = {p["code"] for p in report.problems if p["severity"] == "error"}
    every = {*codes, *failed}
    skipped = {s["code"] for s in report.skipped} & every
    counts = len(every), len(every - failed - skipped), len(failed), len(skipped)
    summary = t("{} 項目中 {} 合格、{} 不合格、{} 未実施", "{} checks: {} passed, {} failed, {} skipped").format(*counts)
    if relaxed := [r["code"] for r in report.relaxed]:
        summary += t(f"。基準をゆるめた項目 {len(relaxed)}（{'・'.join(relaxed)}）", f"; {len(relaxed)} with a relaxed limit ({', '.join(relaxed)})")
    return summary


def _write(root: Path, results: list[dict], report: Report) -> None:
    """合格した項目で測った値も残す"""
    name = "build/temper/report.json"
    report.files["report"] = name
    try:
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(json.dumps(report.data() | {"results": results}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    except OSError as e:
        del report.files["report"]
        report.problem("file", t("結果のファイルを書けない", "cannot write the result file"), severity="warning", file=name, why=e.strerror)


# ---- volund-temper を用意する --------------------------------------------------


def _host(report: Report) -> Path:
    """初めて使うときと、ソースが変わったときにビルドして、キャッシュに置く"""
    key = hashlib.sha256(f"{sys.platform} {platform.machine()}".encode())
    sources = []
    for top in ("temper", "third_party/clap", "third_party/vst3"):
        sources += sorted(path for path in (forge.VOLUND / top).rglob("*") if path.is_file())
    for path in sources:
        key.update(path.relative_to(forge.VOLUND).as_posix().encode() + b"\0" + path.read_bytes())
    suffix = ".exe" if sys.platform == "win32" else ""
    home = _cache() / "temper"
    host = home / f"volund-temper-{key.hexdigest()[:16]}{suffix}"
    if host.exists():
        return host
    env = _tools(report)
    cmake = shutil.which("cmake", path=env["PATH"])  # Windows では、名前だけだと env の PATH を探さない
    try:
        home.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=home) as work:
            for command in ([cmake, "-S", forge.VOLUND / "temper", "-B", work, "-G", "Ninja"], [cmake, "--build", work]):
                done = subprocess.run(command, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8", errors="replace")
                if done.returncode != 0:
                    report.summary = t("検査の道具をビルドできない", "cannot build the test host")
                    report.problem("build", report.summary, found="\n".join(done.stdout.splitlines()[-20:]))
                    raise Stop(BUILD)
            os.replace(Path(work) / f"volund-temper{suffix}", host)
    except OSError as e:
        report.summary = t("検査の道具を、キャッシュに置けない", "cannot put the test host in the cache")
        report.problem("file", report.summary, file=e.filename, why=e.strerror, fix=t("環境変数 VOLUND_CACHE で、書ける場所に変える", "point VOLUND_CACHE to a place you can write to"))
        raise Stop(BUILD) from None
    return host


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


def _tools(report: Report) -> dict[str, str]:
    """検査の道具のビルドに使う環境変数。足りないものがあれば、入れ方を出して止める"""
    env = {"PATH": os.defpath, **os.environ, "LC_ALL": "C", "VSLANG": "1033", "CLICOLOR_FORCE": "0"}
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
    cxx = env.get("CXX", "")  # 空白のあるパスも、「ccache g++」のような書き方もある
    if not any(shutil.which(name, path=env["PATH"]) for name in (cxx, *cxx.split()[:1])):
        missing.append("C++")
    for name in missing:
        title = t(f"{name} がない", f"{name} not found") if name != "C++" else t("C++ のコンパイラがない", "no C++ compiler found")
        report.problem("tool", title, found=(cxx or None) if name == "C++" else None, fix=t(*INSTALL.get(sys.platform, INSTALL["linux"])[name]))
    if missing:
        report.summary = t(f"検査の道具を作るのに、足りないものがある: {', '.join(missing)}", f"missing tools to build the test host: {', '.join(missing)}")
        raise Stop(MISSING)
    return env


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


def _cache() -> Path:
    """検査の道具の置き場。製品のフォルダの外なので、どの製品でも同じものを使う"""
    if own := os.environ.get("VOLUND_CACHE"):
        return Path(own).absolute()
    return Path(os.environ["LOCALAPPDATA"]) / "volund" if sys.platform == "win32" else Path.home() / ".cache" / "volund"
