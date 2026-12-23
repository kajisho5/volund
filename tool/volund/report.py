"""全コマンド共通の結果。人向けの表示と、--json の形（docs/spec.md 13・14 章）"""

from __future__ import annotations

import json
import re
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
        self.code = OK  # 終了コード。cli.py が最後に入れる
        self.summary = ""
        self.text = ""  # 頼まれた本文（使い方、番号の説明）。端末にだけ出す
        self.extra: dict = {}  # そのコマンドだけの項目。--json にだけ出す
        self.problems: list[dict] = []
        self.skipped: list[dict] = []
        self.relaxed: list[dict] = []
        self.files: dict[str, str] = {}

    @property
    def ok(self) -> bool:
        return self.code == OK and not any(p["severity"] == "error" for p in self.problems)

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
        if re.fullmatch(r"[CSPRUF]\d\d", code):  # 検査の番号でないもの（使い方の誤りなど）には、説明がない
            item["explain"] = f"volund explain {code}"
        self.problems.append(item)

    def skip(self, code: str, reason: str) -> None:
        self.skipped.append({"code": code, "reason": reason})

    def data(self) -> dict:
        return {
            "volund": VERSION,
            "command": self.command,
            "ok": self.ok,
            "summary": self.summary or next((p["title"] for p in self.problems), self.text.partition("\n")[0]),
            "relaxed": self.relaxed,
            "problems": self.problems,
            "skipped": self.skipped,
            "files": self.files,
        } | self.extra

    def lines(self) -> list[str]:
        out = [t(f"基準をゆるめている {r['code']}: {r['value']}（{r['reason']}）", f"relaxed {r['code']}: {r['value']} ({r['reason']})") for r in self.relaxed]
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

    def show(self, *, as_json: bool, quiet: bool, log: Path) -> None:
        """結果を出す。quiet なら、まとめと、直さなくてよいことは出さない。log は、端末に出しきれない分を書くファイル"""
        if as_json:
            print(json.dumps(self.data(), ensure_ascii=False, indent=2))
            return
        lines = [] if quiet and self.ok else [row for line in self.lines() for row in line.split("\n")]
        room = MAX_LINES - 2  # 「ほか N 行」と、まとめの分
        if len(lines) > room:
            more = t(f"ほか {len(lines) - room} 行", f"{len(lines) - room} more lines")
            try:
                log.parent.mkdir(parents=True, exist_ok=True)
                log.write_text("\n".join(lines) + "\n", encoding="utf-8", errors="backslashreplace")
                more += t(f"。全部は {log}", f"; all of them are in {log}")
            except OSError as e:
                more += t(f"。{log} に書けない（{e}）", f"; cannot write {log} ({e})")
            lines = [*lines[:room], more]
        if lines:
            print("\n".join(lines), file=sys.stderr)
        if self.summary and not quiet and self.summary not in (p["title"] for p in self.problems):  # 同じ文を 2 回出さない
            print(self.summary)
        if self.text:
            print(self.text)
