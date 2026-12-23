"""番号の記録（volund.lock）。決まりは docs/spec.md 4 章"""

from __future__ import annotations

import contextlib
import hashlib
import json
import math
import os
import subprocess
import uuid
from dataclasses import dataclass, field
from pathlib import Path

from .project import Param, Project
from .report import FAILED, Report, Stop, t
from .tomlfile import Rule, Source, Table, choice, flag, pattern, show, text, texts

FILE = "volund.lock"
FORMAT = 1


@dataclass(frozen=True)
class Lock:
    numbers: dict[str, int]  # パラメータの id → 番号
    vst3: str  # 32 桁
    au_type: str
    au_subtype: str
    aax_product: str
    aax_native: dict[str, str]  # mono・stereo → 4 文字


# ---- 製品の番号 --------------------------------------------------------------
# plugin.id だけから決まる。式を変えると、出した製品の番号が変わるので、変えない


def code(seed: str) -> str:
    """4 文字のコード。AU の決まり（大文字を 1 つ以上）に合うよう、1 文字目を大文字にする"""
    letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
    n = int.from_bytes(hashlib.sha256(seed.encode()).digest()[:8], "big")
    n, first = divmod(n, 26)
    out = letters[first]
    for _ in range(3):
        n, i = divmod(n, len(letters))
        out += letters[i]
    return out


def product_ids(plugin_id: str) -> dict:
    product, mono, stereo = (code(plugin_id + part) for part in ("", ":mono", ":stereo"))
    if stereo == mono:  # 同じでは、AAX がモノとステレオを見分けられない
        stereo = code(plugin_id + ":stereo2")
    return {
        "plugin": plugin_id,
        "vst3": uuid.uuid5(uuid.NAMESPACE_URL, "volund:" + plugin_id).hex,
        "au_type": "aufx",  # 今の種類は effect だけ
        "au_subtype": product,
        "aax_product": product,
        "aax_native": {"mono": mono, "stereo": stereo},
    }


# ---- ファイル ----------------------------------------------------------------


@dataclass(frozen=True)
class _Record:
    """volund.lock の中身"""

    ids: dict = field(default_factory=dict)  # 製品の番号
    params: dict[str, dict] = field(default_factory=dict)  # パラメータの id → 記録


_CODE = pattern("[A-Za-z0-9]{4}", 4, ("4 文字のコード", "a 4-character code"), "FiBl")
_IDS = {  # なければ、volund.toml と product_ids の値で埋める
    "plugin": text(128, "com.example.first-blade"),
    "maker": _CODE,
    "vst3": pattern("[0-9a-f]{32}", 32, ("16 進の 32 桁", "32 hexadecimal digits"), "0123456789abcdef0123456789abcdef"),
    "au_type": _CODE,
    "au_subtype": _CODE,
    "aax_product": _CODE,
    "aax_native": Rule((dict,), ("表", "a table"), "{}"),
}
_NATIVE = {"mono": _CODE, "stereo": _CODE}
_NUMBER = Rule((int, float), ("有限の数", "a finite number"), "0.0", math.isfinite)
_PARAM = {
    "n": Rule((int,), ("1 以上の整数", "a whole number from 1"), "1", lambda v: 1 <= v < 2**31, need=True),
    "id": text(64, "drive", need=True),
    "kind": choice("step", "range", need=True),
    "count": Rule((int,), ("段階の数", "the number of steps"), "2", lambda v: v >= 2),
    "steps": Rule((list,), ("段階の名前", "the names of the steps"), '["Off", "On"]', texts),
    "min": _NUMBER,
    "max": _NUMBER,
    "curve": choice("lin", "log", "skew", "symlog", "fader"),
    "k": _NUMBER,
    "retired": flag(False),
}


def _parse(raw: bytes, report: Report) -> _Record:
    fix = t(
        f"手で直さず、コミットしてあるものに戻す：git checkout HEAD -- {FILE}。コミットしたことがなく、まだ誰にも配っていないなら、消してもう一度実行する",
        f"do not edit it; restore the committed one: git checkout HEAD -- {FILE}. "
        "If it was never committed and you never handed out the product, delete it and run this again",
    )
    if b"<<<<<<<" in raw:  # 2 つのブランチが、どちらもパラメータを足したとき
        title = t(f"{FILE} に、マージの衝突が残っている", f"{FILE} has unresolved merge conflicts")
        fix = t(
            f"公開しているほうの記録を残して、もう一度実行する。main へ取り込むときと rebase は git checkout --ours {FILE}、"
            "main を取り込むときは --ours でなく --theirs。足りない番号は volund が付ける",
            f"keep the record of the released branch, then run this again: git checkout --ours {FILE} when merging into main or rebasing, "
            "--theirs instead of --ours when merging main into a branch; volund adds the missing numbers",
        )
        report.problem("C03", title, file=FILE, line=raw.count(b"\n", 0, raw.index(b"<<<<<<<")) + 1, fix=fix)
        raise Stop(FAILED)
    try:
        source = Source(FILE, raw, report, code="C03", fix=fix)
    except Stop:
        raise Stop(FAILED) from None
    top = Table(source)
    version = top.data.get("format")
    if version != FORMAT:
        if type(version) is int and version > FORMAT:
            source.fix = t("volund を新しいバージョンにする", "update volund")
        title = t(f"{FILE} の形式を読めない", f"unknown format of {FILE}")
        top.bad("format", title, found=None if version is None else show(version), expected=f"format = {FORMAT}")
        raise Stop(FAILED)
    top.unknown(("format", "ids", "param"))
    table = top.table("ids")
    ids = {k: v for k, v in table.read(_IDS).items() if v is not None}
    ids["aax_native"] = {k: v for k, v in table.table("aax_native").read(_NATIVE).items() if v is not None}
    entries: dict[str, dict] = {}
    owners: dict[int, str] = {}
    for table in top.tables("param"):
        entry = {k: v for k, v in table.read(_PARAM).items() if v is not None}
        for key in ("count",) if entry.get("kind") == "step" else ("min", "max", "curve"):
            if key not in entry and key not in table.data:
                table.lack(key, _PARAM[key])
        n, name = entry.get("n"), entry.get("id")
        if n in owners or name in entries:
            title = t(f"{FILE} に、同じ番号か id が 2 つある", f"repeated number or id in {FILE}")
            table.bad("n", title, found=f"n = {n}, id = {name}")
        if n is not None and name is not None:
            owners[n], entries[name] = name, entry
    if source.errors:
        raise Stop(FAILED)
    return _Record(ids, entries)


def _read(path: Path, report: Report) -> _Record:
    """手元の記録。まだなければ空"""
    try:
        return _parse(path.read_bytes(), report)
    except FileNotFoundError:
        return _Record()
    except OSError as e:
        report.problem("C03", t(f"{FILE} を読めない", f"cannot read {FILE}"), file=FILE, why=str(e))
        raise Stop(FAILED) from None


def _settled(root: Path, here: _Record) -> _Record:
    """守る記録。git の中ではコミットしてあるもの。git の外では見分けられないので、手元の全部"""
    if git(root, "rev-parse", "--git-dir") is None:
        return here
    committed = []
    for side in ("HEAD", "MERGE_HEAD"):  # MERGE_HEAD は、ほかのブランチを取り込んでいる途中にだけある
        content = git(root, "show", f"{side}:./{FILE}")
        if content is None:
            continue
        try:
            committed.append(_parse(content.encode("utf-8", "surrogateescape"), Report("check")))
        except Stop:  # 壊れたものをコミットしている
            return here
    # 取り込みの途中で番号がぶつかったら、人が選んで手元に残したほうを守る
    chosen = [side for side in committed if not _moved(side, here)]
    return (chosen or committed or [_Record()])[0]


def _moved(kept: _Record, here: _Record) -> list[str]:
    """kept のパラメータのうち、here にないか、番号が違うもの"""
    return [name for name, entry in kept.params.items() if here.params.get(name, {}).get("n") != entry["n"]]


def _content(ids: dict, entries: list[dict]) -> str:
    lines = ["# volund が書く。人は直さず、volund.toml と一緒にコミットする", f"format = {FORMAT}", "", "[ids]"]
    lines += [f"{key:<11} = {json.dumps(value)}" for key, value in ids.items() if key != "aax_native"]
    lines += ["", "[ids.aax_native]"] + [f"{key:<6} = {json.dumps(value)}" for key, value in ids["aax_native"].items()]
    for entry in entries:
        lines += ["", "[[param]]"] + [f"{key:<5} = {json.dumps(value, ensure_ascii=False)}" for key, value in entry.items()]
    return "\n".join(lines) + "\n"


def _write(path: Path, content: str, report: Report) -> None:
    """途中で止まっても壊れないように、別のファイルに書いてから置き換える。変わらなければ触らない"""
    data = content.encode()
    path = path.resolve()  # リンクなら、リンクを残して指す先を書く
    temporary = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    try:
        if path.exists() and path.read_bytes().replace(b"\r\n", b"\n") == data:  # git は、取り出すときに改行を変えることがある
            return
        temporary.write_bytes(data)
        os.replace(temporary, path)
    except OSError as e:
        report.problem("C03", t(f"{FILE} を書けない", f"cannot write {FILE}"), file=FILE, why=str(e))
        raise Stop(FAILED) from None
    finally:
        with contextlib.suppress(OSError):  # うまくいったときは、もうない
            temporary.unlink()


# ---- 番号付け ----------------------------------------------------------------


def _meaning(p: Param) -> dict:
    """変わると、保存した自動化の意味が変わるもの"""
    if p.steps:
        return {"kind": "step", "count": len(p.steps), "steps": list(p.steps)}
    curve = {"curve": p.curve, "k": p.k} if p.curve in ("skew", "symlog") else {"curve": p.curve}
    return {"kind": "range", "min": p.min, "max": p.max} | curve


def _changes(old: dict, new: dict) -> tuple[str, str] | None:
    """(今の値, 記録の値)。意味が変わっていなければ None。段階は、名前を直すことと末尾に足すことだけ認める"""
    before, after = old.get("steps", []), new.get("steps", [])
    moved = next((s for i, s in enumerate(before) if s in after and after.index(s) != i), None)
    if old["kind"] == new["kind"] == "step" and old["count"] <= new["count"]:
        if moved is None:
            return None
        return tuple(t(f"{moved} が {steps.index(moved) + 1} 番目", f"{moved} is number {steps.index(moved) + 1}") for steps in (after, before))
    keys = [k for k in ("kind", "min", "max", "curve", "k", "count") if old.get(k) != new.get(k)]
    if not keys:
        return None
    return tuple(", ".join(f"{k} = {json.dumps(d[k])}" for k in keys if k in d) for d in (new, old))


def update(project: Project, report: Report, *, force: bool = False) -> Lock:
    """新しいパラメータに番号を付けて、volund.lock に書く。互換を壊す変更は C03 で知らせて、何も書かない。

    コミットする前の記録は、まだ誰も使っていないので、自由に書き直す。
    force は、人が volund check --break で認めたとき。壊す変更も書き、注意として残す
    """
    here = _read(project.root / FILE, report)
    kept = _settled(project.root, here)
    in_git = kept is not here
    before = sum(q["severity"] == "error" for q in report.problems)

    def broken(title: str, undo: str, accepted: bool, **more) -> None:
        """accepted は、手元の volund.lock がもうこの変更に合っているか"""
        fix = undo
        if force:
            fix = t(
                "人が認めたので、記録を書き直した。volund.toml と一緒にコミットする",
                "accepted by a person and recorded; commit it together with volund.toml",
            )
        elif accepted:
            fix += t(
                "。人が volund check --break で認めたものなら、コミットする",
                ". If a person accepted it with volund check --break, commit it",
            )
        else:
            if not in_git:
                fix += t(
                    f"。まだ誰にも配っていないなら、{FILE} を消してもう一度実行する",
                    f". If you never handed out the product, delete {FILE} and run this again",
                )
            fix += t(
                "。どうしても変えるなら、人が volund check --break を実行する",
                ". To change it anyway, a person must run volund check --break",
            )
        report.problem("C03", title, severity="warning" if force else "error", fix=fix, **more)

    ids = kept.ids or here.ids
    if ids.get("plugin", project.id) != project.id:
        if kept.ids:
            title = t(f"{FILE} は、別の plugin.id の記録", f"{FILE} belongs to another plugin.id")
            why = t(
                "製品の番号が変わり、曲に入っているプラグインが見つからなくなる",
                "the product ids would change, and songs would no longer find the plug-in",
            )
            undo = t("plugin.id を元に戻す", "restore plugin.id")
            broken(title, undo, here.ids.get("plugin") == project.id, file=FILE, found=project.id, expected=ids["plugin"], why=why)
        ids = {}
    maker = kept.ids.get("maker", project.maker_code)
    if ids and maker != project.maker_code:  # AU と AAX は、作者のコードと製品のコードの組で見分ける
        title = t(f"maker.code が、{FILE} の記録と違う", f"maker.code differs from the record in {FILE}")
        why = t(
            "AU と AAX の番号が変わり、曲に入っているプラグインが見つからなくなる",
            "the AU and AAX ids would change, and songs would no longer find the plug-in",
        )
        undo = t("maker.code を元に戻す", "restore maker.code")
        broken(title, undo, here.ids.get("maker") == project.maker_code, file="volund.toml", found=project.maker_code, expected=maker, why=why)
    now = {"plugin": project.id, "maker": project.maker_code}
    fresh = now | product_ids(project.id)
    ids = fresh | ids | now | {"aax_native": fresh["aax_native"] | ids.get("aax_native", {})}

    edited = _moved(kept, here)
    if here.ids.get("plugin") == kept.ids.get("plugin"):
        edited += [key for key, value in kept.ids.items() if here.ids.get(key) not in (value, now.get(key))]
    if here.params and edited:
        title = t(
            f"{FILE} が書き換えられていたので、コミットしてある番号に戻した",
            f"{FILE} had been edited, so the committed numbers were restored",
        )
        fix = t("手で直さない。番号は volund が付ける", "do not edit it; volund assigns the numbers")
        report.problem("C03", title, severity="warning", file=FILE, found=" ".join(edited), fix=fix)
    taken = {entry["n"] for entry in kept.params.values()}
    known = kept.params | {name: entry for name, entry in here.params.items() if name not in kept.params and entry["n"] not in taken}

    last = max((entry["n"] for entry in known.values()), default=0)
    for p in project.params:
        new = _meaning(p)
        if p.id not in known:
            last += 1
            known[p.id] = {"n": last, "id": p.id} | new
            continue
        changes = _changes(kept.params[p.id], new) if p.id in kept.params else None
        if changes is not None:
            title = t(f"パラメータの意味が、記録と変わっている：{p.id}", f"the meaning of a recorded parameter changed: {p.id}")
            why = t("保存した曲の自動化や設定が、違う音になる", "automation and settings saved in songs would sound different")
            undo = t("元に戻すか、新しい id で足す", "restore it, or add a parameter with a new id")
            accepted = p.id in here.params and _changes(here.params[p.id], new) is None
            broken(title, undo, accepted, file="volund.toml", line=project.lines.get(p.id), found=changes[0], expected=changes[1], why=why)
        known[p.id] = {"n": known[p.id]["n"], "id": p.id} | new
    live = {p.id for p in project.params}
    for name in known.keys() - live:
        known[name] = known[name] | {"retired": True}
    if sum(q["severity"] == "error" for q in report.problems) == before:
        _write(project.root / FILE, _content(ids, sorted(known.values(), key=lambda entry: entry["n"])), report)
    return Lock({name: known[name]["n"] for name in live}, *(ids[key] for key in ("vst3", "au_type", "au_subtype", "aax_product", "aax_native")))


def git(root: Path, *args: str) -> str | None:
    """git の答え。git がないか、失敗したら None"""
    out, error = _git(root, *args)
    return None if error else out


def git_trouble(root: Path) -> str | None:
    """.git があるのに git が使えないときの、その理由"""
    here = root.absolute()
    if not any((folder / ".git").exists() for folder in (here, *here.parents)):
        return None
    return _git(root, "rev-parse", "--git-dir")[1] or None


def _git(root: Path, *args: str) -> tuple[str, str]:
    """(答え, 失敗した理由)"""
    try:
        done = subprocess.run(["git", "-C", str(root), *args], capture_output=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as e:
        return "", str(e)
    said = done.stderr.decode("utf-8", "replace").strip()
    return done.stdout.decode("utf-8", "surrogateescape"), (said or f"git: {done.returncode}") if done.returncode else ""
