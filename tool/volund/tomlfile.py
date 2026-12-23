"""TOML のファイルを、行番号を付けて確かめながら読む。volund.toml と volund.lock で使う"""

from __future__ import annotations

import difflib
import json
import re
import tomllib
import unicodedata
from collections.abc import Callable, Iterable
from dataclasses import dataclass

from .report import USAGE, Report, Stop, t

# ---- 項目 1 つの決まり -------------------------------------------------------


@dataclass(frozen=True)
class Rule:
    kinds: tuple[type, ...]
    expected: tuple[str, str]  # 正しい値（日本語、英語）
    example: str | tuple[str, str]  # 書き方の例
    test: Callable = lambda value: True
    default: object = None
    need: bool = False
    code: str = ""  # 値が正しくないときの番号。空ならファイルごとの番号
    missing: str = ""  # 項目がないときの番号
    lines: bool = False  # 改行してよい文
    repair: Callable[[str], str] | None = None  # よくある書き間違いを直したもの


def is_text(value: object, limit: int) -> bool:
    return type(value) is str and 1 <= len(value) <= limit and value == value.strip()


def texts(value: list, limit: int = 64) -> bool:
    return all(is_text(v, limit) for v in value)


def text(limit: int, *example: str, **more) -> Rule:
    expected = (f"1〜{limit} 文字。前後に空白を置かない", f"1 to {limit} characters, no spaces around it")
    return Rule((str,), expected, (f'"{example[0]}"', f'"{example[-1]}"'), lambda v: is_text(v, limit), **more)


def pattern(form: str, limit: int, expected: tuple[str, str], example: str, **more) -> Rule:
    return Rule((str,), expected, f'"{example}"', lambda v: len(v) <= limit and re.fullmatch(form, v) is not None, **more)


def flag(default: bool) -> Rule:
    return Rule((bool,), ("true か false", "true or false"), "true", default=default)


def choice(*options: str, **more) -> Rule:
    return Rule((str,), ("・".join(options), " or ".join(options)), f'"{options[0]}"', lambda v: v in options, **more)


# ---- 場所と、見つかった値 ----------------------------------------------------

_ERRORS = {  # tomllib の文の始まり → 日本語。上から見て、初めに合ったもの
    "Invalid value": '値の書き方が違う。文字は "Soft"、数は 0.5、はいといいえは true と false のように、半角で書く',
    "Invalid date or datetime": "ない日付か時刻が書いてある",
    "Invalid statement": "「項目 = 値」の形になっていない",
    "Invalid initial character for a key part": "項目か表の名前の書き方が違う。使えるのは英数字・_・-",
    "Expected '=' after a key": "「項目 = 値」の形になっていない",
    "Expected newline": "値のあとに、よけいな文字がある（単位、「,」、1 行に 2 つ目の項目など）",
    "Cannot overwrite a value": "同じ項目が 2 回ある",
    "Duplicate inline table key": "同じ項目が 2 回ある",
    "Cannot declare": "同じ表が 2 回ある",
    "Cannot redefine namespace": "同じ表が 2 回ある",
    "Cannot mutate immutable namespace": "値として書き終えたものに、あとから項目を足している",
    "Expected ']": "表の名前が ] で閉じていない",
    "Unclosed array": "[ が閉じていない",
    "Unclosed inline table": "{ が閉じていない",
    "Unterminated string": '文字を閉じる " がない',
    "Illegal character '\\n'": '文字を閉じる " がない',
    "Expected \"'": "文字を閉じる ' がない",
    "Found invalid character '\\n'": "文字を閉じる ' がない",
    "Illegal character": "目に見えない制御文字がある",
    "Found invalid character": "目に見えない制御文字がある",
    "Unescaped": '"" の中の \\ は、\\\\ と 2 つ書く',
    "Invalid hex value": '"" の中の \\ は、\\\\ と 2 つ書く',
    "Escaped character is not": "\\u で書いた文字がない",
    "Exceeds the limit": "数の桁が多すぎる",
}

_TOKEN = re.compile(
    r'"""(?:[^\\]|\\.)*?"{3,5}|\'\'\'.*?\'{3,5}|"(?:[^"\\\n]|\\.)*"|\'[^\'\n]*\'|#[^\n]*|[\[\]{}\n]', re.S
)


def _statements(content: str):
    """(始まりの行, 文) を順に返す。文字列と括弧の中の改行では切らない"""
    start = depth = 0
    line = 1
    for m in _TOKEN.finditer(content):
        depth += {"[": 1, "{": 1, "]": -1, "}": -1}.get(m[0], 0)
        if m[0] == "\n" and depth == 0:
            statement = content[start : m.end()]
            yield line, statement
            line += statement.count("\n")
            start = m.end()


def _line_numbers(content: str) -> dict[tuple, int]:
    """("param", 3, "min") のような場所から行番号を引く表。tomllib は場所を教えないので、文ごとに読み直して作る"""
    lines: dict[tuple, int] = {}
    last: dict[tuple, int] = {}  # [[...]] が何番目まで来たか
    here: tuple = ()

    def mark(path: tuple, value: object, line: int) -> None:
        lines.setdefault(path, line)
        inside = value.items() if isinstance(value, dict) else enumerate(value) if isinstance(value, list) else ()
        for key, v in inside:
            mark((*path, key), v, line)

    for line, statement in _statements(content + "\n"):
        data = tomllib.loads(statement)
        if not statement.lstrip().startswith("["):
            for key, value in data.items():
                mark((*here, key), value, line)
            continue
        here = ()
        while data:
            ((key, data),) = data.items()
            here = (*here, key)
            lines.setdefault(here, line)
            if isinstance(data, list):
                last[here] = last.get(here, -1) + 1
                data = None
            if here in last:
                here = (*here, last[here])
        lines[here] = line
    return lines


def sample(rule: Rule) -> str:
    return rule.example if isinstance(rule.example, str) else t(*rule.example)


def show(value: object) -> str:
    """見つかった値を、TOML に近い書き方で"""
    try:
        s = json.dumps(value, ensure_ascii=False, default=str)
    except ValueError:  # Python は、桁の多すぎる整数を文字にしない
        return t("桁の多すぎる整数", "a whole number with too many digits")
    return s if len(s) <= 80 else s[:77] + "..."


def odd(s: str, lines: bool = False) -> str | None:
    """名前や説明に入れてはいけない文字：制御文字、改行、文字の並ぶ向きを変える印、UTF-8 にできないもの"""
    turning = ("LRE", "RLE", "LRO", "RLO", "PDF", "LRI", "RLI", "FSI", "PDI")
    for c in s:
        if unicodedata.bidirectional(c) in turning or (unicodedata.category(c) in ("Cc", "Cs", "Zl", "Zp") and not (lines and c == "\n")):
            return c
    return None


# ---- ファイルと表 ------------------------------------------------------------


class Source:
    """TOML のファイル 1 つ。読めなければ Stop(USAGE) を投げる"""

    def __init__(self, file: str, raw: bytes, report: Report, *, code: str, fix: str | None = None) -> None:
        self.file, self.report, self.code, self.fix = file, report, code, fix
        self.errors = 0
        self.later: dict[str, tuple[str, str]] = {}  # 書いてもまだ動かない項目
        self.homes: dict[str, Iterable[str]] = {}  # 表の名前と、その中に書ける項目
        self.lines: dict[tuple, int] = {}
        try:
            content = raw.decode("utf-8-sig").replace("\r\n", "\n")
            self.data = tomllib.loads(content)
        except UnicodeDecodeError as e:
            line = raw.count(b"\n", 0, e.start) + 1
            fix = t("エディターで、文字コードを UTF-8 にして保存し直す", "save the file as UTF-8")
            self._stop(t("UTF-8 ではない文字がある", "not UTF-8"), line=line, fix=fix)
        except RecursionError:
            self._stop(t("括弧の入れ子が深すぎる", "brackets are nested too deeply"))
        except ValueError as e:
            self._broken(content, str(e))
        self.lines = _line_numbers(content)

    def _broken(self, content: str, message: str) -> None:
        rows = content.split("\n")
        place = re.search(r" \(at (?:line (\d+), column \d+|end of document)\)", message)
        line = int(place[1] or len(rows)) if place else None
        ja = next((v for k, v in _ERRORS.items() if message.startswith(k)), message)
        fix = t("この行か、その前の行の書き方を直す", "fix this line or the one before it")
        if message.startswith(("Unterminated", "Unclosed", "Expected \"'")) and message.endswith("(at end of document)"):
            fix = t("ここより上のどこかで閉じ忘れている。上から順に探して閉じる", "something above this line was never closed; look for it from the top")
        row = rows[line - 1].strip(" \t")[:80] if line else ""
        self._stop(
            t("TOML として読めない", "not valid TOML"),
            line=line,
            found="".join(c if c.isprintable() else f"<U+{ord(c):04X}>" for c in row) or None,
            why=t(ja, message),
            fix=fix,
        )

    def _stop(self, title: str, **more) -> None:
        self.problem(title, **more)
        self.report.summary = t(f"{self.file} を読めなかった", f"could not read {self.file}")
        raise Stop(USAGE)

    def problem(self, title: str, *, code: str = "", severity: str = "error", **more) -> None:
        self.errors += severity == "error"
        if self.fix is not None:
            more["fix"] = self.fix
        self.report.problem(code or self.code, title, severity=severity, file=self.file, **more)


class Table:
    def __init__(self, source: Source, path: tuple = (), data: dict | None = None) -> None:
        self.source, self.path = source, path
        self.data = source.data if data is None else data
        self.name = ".".join(k for k in path if isinstance(k, str))
        self.listed = bool(path) and isinstance(path[-1], int)  # [[...]] の 1 つ

    def label(self, key: str) -> str:
        return f"{self.name}.{key}" if self.name else key

    def line(self, key: str | None = None) -> int | None:
        return self.source.lines.get(self.path if key is None else (*self.path, key))

    def bad(self, key: str | None, title: str, **more) -> None:
        """key の行を指して知らせる。None なら表の始まり"""
        owner = self.data.get("id", self.data.get("name")) if self.listed else None
        if isinstance(owner, str) and owner and key != "id":
            owner = show(owner)[1:-1]
            title += t(f"（{owner}）", f" ({owner})")
        self.source.problem(title, line=self.line(key), **more)

    def wait(self, key: str) -> None:
        """書いてあるのにまだ動かない項目を、1 回だけ知らせる"""
        label = self.label(key)
        # false は「使わない」。まだないものを使わないのだから、書いたとおりになっている
        if label not in self.source.later or self.data.get(key, False) is False:
            return
        ja, en = self.source.later.pop(label)
        self.bad(
            key,
            t(f"{label} はまだ使えない", f"{label} does not work yet"),
            severity="warning",
            why=t(f"{ja}が、まだできていない", f"{en} is not implemented yet"),
            fix=t("書いたままでよい。今は何も変わらない", "you can keep it; it has no effect for now"),
        )

    def read(self, rules: dict[str, Rule]) -> dict:
        """決まりに合う値を集める。合わないものは知らせて None にする"""
        self.unknown(rules)
        out = {}
        for key, rule in rules.items():
            value = self.data.get(key)
            if rule.lines and isinstance(value, str):
                value = value.strip()
            if value is None or (rule.need and value == ""):
                out[key] = rule.default
                if rule.need:
                    self.lack(key, rule)
                continue
            out[key] = value if self._good(key, value, rule) else None
            self.wait(key)
        return out

    def lack(self, key: str, rule: Rule, more: tuple[str, str] = ("", "")) -> None:
        where = f"[[{self.name}]]" if self.listed else f"[{self.name}]"
        self.bad(
            None,
            t(f"{self.label(key)} がない", f"{self.label(key)} is missing"),
            code=rule.missing,
            expected=t(*rule.expected),
            fix=t(f"{where} に {key} = {sample(rule)} のように書く", f"add a line such as {key} = {sample(rule)} to {where}") + t(*more),
        )

    def _good(self, key: str, value: object, rule: Rule) -> bool:
        for s in value if isinstance(value, list) else [value]:
            hidden = odd(s, rule.lines) if isinstance(s, str) else None
            if hidden is not None:
                self.bad(
                    key,
                    t(f"{self.label(key)} に使えない文字がある", f"{self.label(key)} contains a character that is not allowed"),
                    code=rule.code,
                    found=f"U+{ord(hidden):04X}",
                    expected=t("目に見える文字", "visible characters"),
                    fix=t("その文字を消す", "remove it"),
                )
                return False
        if type(value) in rule.kinds and rule.test(value):
            return True
        better = rule.repair(value) if rule.repair and isinstance(value, str) else None
        example = show(better) if better is not None and rule.test(better) else sample(rule)
        self.bad(
            key,
            t(f"{self.label(key)} の値が正しくない", f"{self.label(key)} has a wrong value"),
            code=rule.code,
            found=show(value),
            expected=t(*rule.expected),
            fix=t(f"{key} = {example} のように書く", f"write it like {key} = {example}"),
        )
        return False

    def unknown(self, known: Iterable[str]) -> None:
        for key in self.data:
            if key in known:
                continue
            near = difflib.get_close_matches(key, known, 1)
            home = next((name for name, items in self.source.homes.items() if key in items), None)
            if near:
                fix = t(f"{near[0]} の書き間違いなら直す", f"did you mean {near[0]}?")
            elif home:
                fix = t(f"[{home}] の中に書く", f"move it to [{home}]")
            else:
                fix = t("消す", "remove it")
            name = self.label(show(key)[1:-1])
            self.bad(
                key,
                t(f"知らない項目がある：{name}", f"unknown item: {name}"),
                expected=t("使える項目：", "known items: ") + " ".join(known),
                fix=fix,
            )

    def table(self, key: str) -> Table:
        """[key] の表。なければ空の表"""
        self.wait(key)
        value, path = self.data.get(key, {}), (*self.path, key)
        if isinstance(value, dict):
            return Table(self.source, path, value)
        head = f"[{self.label(key)}]"
        if isinstance(value, list) and value and isinstance(value[0], dict):
            self.bad(key, t("括弧が多い", "too many brackets"), found=f"[{head}]", expected=head, fix=t(f"{head} と書く", f"write {head}"))
            return Table(self.source, (*path, 0), value[0])
        self.bad(
            key,
            t(f"{self.label(key)} は表で書く", f"{self.label(key)} must be a table"),
            found=show(value),
            expected=head,
            fix=t(f"{head} の行を書き、その下に項目を並べる", f"write the line {head} and put the items below it"),
        )
        return Table(self.source, path, {})

    def tables(self, key: str) -> list[Table]:
        """[[key]] の並び。なければ空"""
        self.wait(key)
        value, path = self.data.get(key, []), (*self.path, key)
        head = f"[[{self.label(key)}]]"
        if isinstance(value, dict):
            self.bad(key, t("括弧が足りない", "missing brackets"), found=head[1:-1], expected=head, fix=t(f"{head} と書く", f"write {head}"))
            return [Table(self.source, path, value)]
        if isinstance(value, list) and all(isinstance(v, dict) for v in value):
            return [Table(self.source, (*path, i), v) for i, v in enumerate(value)]
        self.bad(
            key,
            t(f"{self.label(key)} は表の並びで書く", f"{self.label(key)} must be an array of tables"),
            found=show(value),
            expected=head,
            fix=t(f"1 つごとに {head} の行を書き、その下に項目を並べる", f"write the line {head} for each one and put its items below it"),
        )
        return []
