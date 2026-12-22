"""全コマンド共通の結果。人向けの表示と、--json の形（docs/spec.md 13・14 章）"""

from __future__ import annotations

import json
import sys
from pathlib import Path

from . import VERSION

# 終了コード（docs/spec.md 13 章）
OK, FAILED, USAGE, MISSING, BUILD, PERSON, STOPPED = 0, 1, 2, 3, 4, 5, 130

MAX_LINES = 60  # 端末に出す行数の上限

_lang = "ja"


def set_language(lang: str) -> None:
    global _lang
    _lang = lang


def t(ja: str, en: str) -> str:
    """表示の文。日本語と英語を並べて書く"""
    return en if _lang == "en" else ja


class Stop(Exception):
    """ここで終わる。理由は、投げる前に Report へ入れておく"""

    def __init__(self, code: int) -> None:
        super().__init__(code)
        self.code = code


class Report:
    def __init__(self, command: str) -> None:
        self.command = command
        self.summary = ""
        self.problems: list[dict] = []
        self.skipped: list[dict] = []
        self.relaxed: list[dict] = []
        self.files: dict[str, str] = {}

    @property
    def ok(self) -> bool:
        return not any(p["severity"] == "error" for p in self.problems)

    def problem(
        self,
        code: str,
        title: str,
        *,
        severity: str = "error",
        file: str | Path | None = None,
        line: int | None = None,
        found: str | None = None,
        expected: str | None = None,
        why: str | None = None,
        fix: str | None = None,
    ) -> None:
        """見つけた問題。file・why・fix は、分かるときだけ渡す。推測で埋めない"""
        item: dict = {"code": code, "severity": severity, "title": title}
        if file is not None:
            item["where"] = {"file": str(file)} | ({"line": line} if line is not None else {})
        for key, value in (("found", found), ("expected", expected), ("why", why), ("fix", fix)):
            if value is not None:
                item[key] = value
        item["explain"] = f"volund explain {code}"
        self.problems.append(item)

    def skip(self, code: str, reason: str) -> None:
        self.skipped.append({"code": code, "reason": reason})

    def data(self) -> dict:
        return {
            "volund": VERSION,
            "command": self.command,
            "ok": self.ok,
            "summary": self.summary,
            "relaxed": self.relaxed,
            "problems": self.problems,
            "skipped": self.skipped,
            "files": self.files,
        }

    def lines(self) -> list[str]:
        out: list[str] = []
        for p in self.problems:
            where = p.get("where")
            place = f"{where['file']}:{where['line']}: " if where and "line" in where else f"{where['file']}: " if where else ""
            mark = t("エラー", "error") if p["severity"] == "error" else t("注意", "warning")
            out.append(f"{place}{mark} {p['code']}: {p['title']}")
            for key, label in (
                ("found", t("見つかった値", "found")),
                ("expected", t("正しい値", "expected")),
                ("why", t("原因", "why")),
                ("fix", t("直し方", "fix")),
            ):
                if key in p:
                    out.append(f"  {label}: {p[key]}")
        out += [t(f"未実施 {s['code']}: {s['reason']}", f"skipped {s['code']}: {s['reason']}") for s in self.skipped]
        return out

    def show(self, *, as_json: bool, quiet: bool) -> None:
        if as_json:
            print(json.dumps(self.data(), ensure_ascii=False, indent=2))
            return
        lines = self.lines()
        if len(lines) > MAX_LINES:
            more = len(lines) - MAX_LINES
            lines = lines[:MAX_LINES] + [t(f"ほか {more} 行", f"{more} more lines")]
        if lines and not (quiet and self.ok):
            print("\n".join(lines), file=sys.stderr)
        if self.summary and not quiet:
            print(self.summary)
