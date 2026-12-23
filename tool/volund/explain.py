"""volund explain：検査の番号の、原因・直し方・直した例を出す。文は explain.toml にある"""

from __future__ import annotations

import textwrap
import tomllib
from argparse import ArgumentParser, Namespace
from pathlib import Path

from .report import USAGE, Report, Stop, t
from .temper import NOT_YET


def options(parser: ArgumentParser) -> None:
    parser.add_argument("code", metavar="CODE", help=t("S01 のような検査の番号", "a check code such as S01"))


def load() -> dict[str, dict]:
    return tomllib.loads(Path(__file__).with_name("explain.toml").read_text(encoding="utf-8"))


def run(args: Namespace, report: Report) -> None:
    entries = load()
    code = args.code.upper()
    if code not in entries:
        fix = t("結果に出た番号を、そのまま書く", "use a code from a result")
        report.problem("usage", t(f"知らない番号：{args.code}", f"unknown code: {args.code}"), expected=" ".join(entries), fix=fix)
        raise Stop(USAGE)
    entry = {key: t(*text) if isinstance(text, list) else text for key, text in entries[code].items()}
    entry["example"] = entry["example"].strip("\n")
    lines = [t("原因: ", "Cause: ") + entry["why"], t("直し方: ", "Fix: ") + entry["fix"], t("例:", "Example:"), textwrap.indent(entry["example"], "  ")]
    if code in NOT_YET:
        entry["not_yet"] = t(*NOT_YET[code])
        lines.insert(0, t("今は動かない: ", "Does not run now: ") + entry["not_yet"])
    report.summary = f"{code} {entry['title']}"
    report.text = "\n".join(lines)
    report.extra["check"] = {"code": code} | entry
