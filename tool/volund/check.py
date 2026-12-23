"""volund check：コンパイラも SDK も使わずに、設定と番号を確かめる（検査 C、docs/spec.md 15 章）"""

from __future__ import annotations

import os
import re
import sys
from argparse import ArgumentParser, Namespace
from collections.abc import Iterator
from pathlib import Path

from . import lock, project
from .lock import Lock, git, git_trouble
from .project import Project
from .report import FAILED, PERSON, USAGE, Report, Stop, t

CODES = ("C01", "C02", "C03", "C04", "C05", "C06", "C07")
MADE = ("build", "dist", "target")  # 道具と cargo が作るフォルダ。調べない


def options(parser: ArgumentParser) -> None:
    one = parser.add_mutually_exclusive_group()
    about = t("この中の製品を全部調べ、製品どうしの重なりも見る", "check every product in the folder, and clashes between them")
    one.add_argument("--all", metavar="DIR", type=Path, help=about)
    about = t("番号の互換を壊す変更を認める。人だけができる", "accept a change that breaks compatibility; only a person can do this")
    one.add_argument("--break", dest="force", action="store_true", help=about)


def inspect(root: Path, report: Report, *, force: bool = False) -> tuple[Project, Lock]:
    """製品 1 つの検査。forge と temper も、始める前にこれを呼ぶ。だめなら Stop を投げる。force は lock.update と同じ"""
    before = _errors(report)
    product = project.load(root, report)
    _forbidden(root, report)
    try:
        numbers = lock.update(product, report, force=force)
        _committed(root, report)
        _aax(product, report)
    except Stop:  # volund.lock を読めなかった。理由は report に入っている
        report.skip("C05", t("先に C03 を直す", "fix C03 first"))
    failed = _errors(report) - before
    if failed:
        report.summary = t(f"volund check に不合格が {failed} 件あるので、ここで止めた", f"stopped: volund check found {failed} problem(s)")
        raise Stop(FAILED)
    return product, numbers


def _errors(report: Report) -> int:
    return sum(p["severity"] == "error" for p in report.problems)


def _committed(root: Path, report: Report) -> None:
    """C03：volund.toml だけをコミットして、番号の記録を忘れていないか"""
    if git(root, "rev-parse", "--git-dir") is None:
        trouble = git_trouble(root)
        if trouble is not None:
            title = t(f"git が使えないので、{lock.FILE} をコミットしてあるものと比べていない", f"git does not work here, so {lock.FILE} was not compared with the committed one")
            fix = t("git を入れるか、原因の文にあるコマンドを実行する", "install git, or run the command git suggests")
            report.problem("C03", title, severity="warning", file=lock.FILE, why=" ".join(trouble.split()), fix=fix)
        return
    saved = {}
    for name in (project.FILE, lock.FILE):
        tracked = git(root, "ls-files", "--", name)
        changed = git(root, "status", "--porcelain", "--", name)
        saved[name] = bool(tracked) and changed == ""
    if saved[project.FILE] and not saved[lock.FILE]:
        title = t(f"{lock.FILE} の今の中身が、コミットされていない", f"the current {lock.FILE} is not committed")
        why = t("ほかの PC でビルドすると、違う番号が付くことがある", "a build on another computer may give parameters different numbers")
        fix = t(f"コミットする：git add {lock.FILE} && git commit", f"commit it: git add {lock.FILE} && git commit")
        report.problem("C03", title, file=lock.FILE, why=why, fix=fix)


def _aax(product: Project, report: Report) -> None:
    """C05：AAX を作るときに要る指定がそろっているか。チャンネル構成ごとの番号は、lock.update がいつもそろえる"""
    if "aax" not in product.formats:
        report.skip("C05", t("formats.build に aax がない", "formats.build does not include aax"))
        return
    if not any(name in project.FEATURES and name not in ("audio-effect", "mono", "stereo") for name in product.features):
        title = t("AAX の分類を決められない", "cannot choose an AAX category")
        fix = t('plugin.features に、"equalizer" や "compressor" のような分類を足す', 'add a feature such as "equalizer" or "compressor" to plugin.features')
        report.problem("C05", title, file=project.FILE, found=" ".join(product.features), fix=fix)
    placed = {name for page in product.pages for name in page.params}
    lost = [p.id for p in product.params[1:] if p.automate and p.id not in placed]
    if lost:
        title = t(f"どのページにもないパラメータが {len(lost)} ある", f"{len(lost)} parameter(s) are on no page")
        why = t("操作卓から動かせない", "they cannot be moved from a control surface")
        fix = t("[[page]] に足すか、[[page]] を全部消して自動に任せる", "add them to a [[page]], or remove every [[page]] to have them made automatically")
        report.problem("C05", title, file=project.FILE, found=" ".join(lost), why=why, fix=fix)
    owners: dict[str, str] = {}
    for p in product.params:
        for name in dict.fromkeys((p.name, *p.short)):
            if owners.setdefault(name, p.id) != p.id:
                title = t(f"操作卓に出る名前が重なっている：{name}", f"two parameters show the same name on a control surface: {name}")
                fix = t("片方の name か short を変える", "change name or short of one of them")
                report.problem("C05", title, file=project.FILE, line=product.lines.get(p.id), found=f"{owners[name]}, {p.id}", fix=fix)


_FORBIDDEN = (
    (re.compile(r"(^|/)aax[^/]*sdk[^/]*/|(^|/)AAX(_\w+)?\.(h|hpp|cpp|mm)$", re.I), ("AAX の SDK", "the AAX SDK")),
    (re.compile(r"\.(p8|p12|pfx|pem|key)$|(^|/)\.env(?!\.example$)(\.[^/]*)?$", re.I), ("鍵や秘密の設定", "a key or secret settings")),
)
_PRIVATE_KEY = re.compile(rb"-----BEGIN [A-Z ]*PRIVATE KEY-----")


def _inside(folders: list[str]) -> list[str]:
    """道具が作ったものと、隠しフォルダは調べない"""
    return [name for name in folders if name not in MADE and not name.startswith(".")]


def _walk(top: Path) -> Iterator[str]:
    """中にあるファイル"""
    for folder, folders, names in os.walk(top):
        folders[:] = _inside(folders)
        yield from ((Path(folder) / name).relative_to(top).as_posix() for name in names)


def _forbidden(root: Path, report: Report) -> None:
    """C06：リポジトリに入れてはいけないもの。git の中では、コミットされうるファイルだけを見る"""
    listed = git(root, "ls-files", "-z", "--cached", "--others", "--exclude-standard")
    told: set[str] = set()
    for name in sorted(_walk(root) if listed is None else filter(None, listed.split("\0"))):
        path = root / name
        kind = next((kind for form, kind in _FORBIDDEN if form.search(name)), None)
        try:
            if kind is None and path.is_file() and path.stat().st_size < 1_000_000 and _PRIVATE_KEY.search(path.read_bytes()):
                kind = ("秘密鍵", "a private key")
        except OSError as e:
            report.problem("C06", t("中身を調べられないファイルがある", "cannot look into a file"), severity="warning", file=name, why=str(e))
        if kind is None or kind[0] in told:
            continue
        told.add(kind[0])  # SDK は何百もファイルがあるので、種類ごとに 1 つだけ出す
        title = t(f"{kind[0]}が、製品のフォルダに入っている", f"the product folder contains {kind[1]}")
        fix = t("フォルダの外へ移す。コミットしたことがある鍵は、作り直す", "move it out of the folder; replace any key that was ever committed")
        report.problem("C06", title, file=name, fix=fix)


def walk_links(top: Path) -> Iterator[tuple[str, list[str], list[str]]]:
    """os.walk と同じ。ただし、リンクの先も見る。リンクの輪に入らないよう、同じ所は 1 回だけ"""
    seen = set()
    for folder, folders, names in os.walk(top, followlinks=True):
        real = os.path.realpath(folder)
        if real in seen:
            folders.clear()
            continue
        seen.add(real)
        yield folder, folders, names


def _products(top: Path) -> list[Path]:
    """製品のフォルダ"""
    found = []
    for folder, folders, names in walk_links(top):
        folders[:] = sorted(_inside(folders))
        if project.FILE in names:
            found.append(Path(folder).relative_to(top))
    return sorted(found)


def _clashes(products: dict[str, tuple[Project, Lock]], report: Report) -> set[str]:
    """C04：製品どうしで、番号や名前が重なっていないか。直すほうのフォルダを返す"""
    owners: dict[tuple, str] = {}
    clashed = set()
    for folder, (p, n) in products.items():
        ids = {
            "plugin.id": p.id,
            "plugin.name": p.name.casefold(),  # ファイルの名前になる。大文字と小文字を区別しない OS がある
            "vst3": n.vst3,
            "AU": f"{n.au_type} {n.au_subtype} {p.maker_code}",
            "AAX": f"{p.maker_code} {n.aax_product}",
        }
        same = [key for key, value in ids.items() if owners.setdefault((key, value), folder) != folder]
        if "plugin.id" in same:  # ほかの番号は plugin.id から決まるので、どれも同じになる
            same = [key for key in same if key.startswith("plugin.")]
        for key in same:
            first, item = owners[key, ids[key]], "plugin.name" if key == "plugin.name" else "plugin.id"
            title = t(f"{key} が、{first} と同じ：{ids[key]}", f"{key} is the same as in {first}: {ids[key]}")
            fix = t(f"まだ配っていないほうの {item} を変える", f"change {item} of the one you have not released")
            report.problem("C04", title, file=f"{folder}/{project.FILE}", fix=fix)
            clashed.add(folder)
    return clashed


def _all(folder: Path, report: Report) -> None:
    folders = _products(folder)
    products, bad = {}, set()
    for inside in folders:
        name, own = inside.as_posix(), Report(report.command)
        try:
            products[name] = inspect(folder / inside, own)
        except Stop:  # 理由は own に入っている。ほかの製品は続けて調べる
            bad.add(name)
        for problem in own.problems:
            problem["where"]["file"] = f"{name}/{problem['where']['file']}"
        report.problems += own.problems
        report.skipped += [s for s in own.skipped if s not in report.skipped]
    if not folders:
        title = t(f"{project.FILE} が 1 つもない", f"no {project.FILE} found")
        report.problem("C01", title, file=folder, fix=t("製品が入っているフォルダを指す", "point to the folder that holds the products"))
        raise Stop(USAGE)
    bad |= _clashes(products, report)
    report.summary = t(f"製品 {len(folders)} 個中 {len(folders) - len(bad)} 個合格", f"{len(folders) - len(bad)} of {len(folders)} products passed")


def _breaking(root: Path) -> tuple[str, str]:
    """(製品名, 互換を壊す変更の知らせ)。なければ、どちらも空"""
    trial = Report("check")
    try:
        product = project.load(root, trial)
        lock.update(product, trial)
    except Stop:
        return "", ""  # 同じ理由を、このあとの inspect が知らせる
    trial.problems = [p for p in trial.problems if p["severity"] == "error"]
    return (product.name, "\n".join(trial.lines())) if trial.problems else ("", "")


def _confirm(root: Path, report: Report) -> bool:
    """--break：互換を壊してよいかを、端末の前の人に確かめる。壊すものがなければ聞かずに False"""

    def refuse(ja: str, en: str) -> None:
        report.summary = t(ja, en)
        report.problem("person", report.summary)
        raise Stop(PERSON)

    if not (sys.stdin.isatty() and sys.stderr.isatty()):
        refuse("--break は、人が端末で実行したときだけ使える", "--break only works when a person runs it in a terminal")
    shown = _breaking(root)
    name, changes = shown
    if not changes:
        return False
    print(changes, file=sys.stderr)
    question = t(f"続けるなら、製品名（{name}）を打ち込む：", f"type the product name ({name}) to go on: ")
    print(question, end="", file=sys.stderr, flush=True)
    if sys.stdin.readline().strip() != name:
        refuse("製品名が違うので、何も変えていない", "the name does not match; nothing was changed")
    if _breaking(root) != shown:  # 見せていない変更まで、認めたことにしない
        refuse("聞いている間に設定が変わったので、何も変えていない。もう一度実行する", "the settings changed while asking; nothing was changed. Run this again")
    return True


def run(args: Namespace, report: Report) -> None:
    if args.all is not None:
        _all(args.all, report)
        return
    force = args.force and _confirm(args.root, report)
    try:
        inspect(args.root, report, force=force)
    except Stop as stop:
        if stop.code != FAILED:
            raise
    report.skip("C04", t("ほかの製品との重なりは、--all <フォルダ> で調べる", "use --all <folder> to look for clashes with other products"))
    skipped = {s["code"] for s in report.skipped}
    failed = {p["code"] for p in report.problems if p["severity"] == "error"}
    passed = len(set(CODES) - skipped - failed)
    report.summary = t(
        f"{len(CODES)} 項目中 {passed} 合格、{len(failed)} 不合格、{len(skipped)} 未実施",
        f"{len(CODES)} checks: {passed} passed, {len(failed)} failed, {len(skipped)} skipped",
    )
