"""volund.toml の id と文字を、Rust の名前と文字列にする"""

from __future__ import annotations

import re
import unicodedata

# 言語が使う名前と、将来のために空けてある名前
KEYWORDS = frozenset(
    """Self abstract as async await become box break const continue crate do dyn else enum extern false final fn for gen if
    impl in let loop macro match mod move mut override priv pub ref return self static struct super trait true try type
    typeof unsafe unsized use virtual where while yield""".split()
)

# 製品のコードが必ず使う名前。段階の型に付けると、そちらが隠れてしまう
TAKEN = ("Params", "Effect", "Block", "Buffer", "Context", "Setup", "Default", "Option", "Result", "String", "Vec", "Box")

SIGNS = {"+": "Plus", "-": "Minus", "\u2212": "Minus", "#": "Sharp", "\u266f": "Sharp", "\u266d": "Flat", "\u221e": "Infinity"}


def usable(name: str) -> bool:
    return name not in KEYWORDS


def member(param_id: str) -> str:
    return param_id.replace(".", "_")


def _joined(words: list[str]) -> str:
    """SoftClip のように、頭を大文字にしてつなぐ。数字どうしの間には _ を入れる（1/4 と 14 を分けるため）"""
    out = ""
    for word in words:
        out += ("_" if out[-1:].isdigit() and word[0].isdigit() else "") + word[0].upper() + word[1:]
    return out


def type_name(param_id: str) -> str:
    """段階のあるパラメータの型の名前。filter.type → FilterType"""
    return _joined(re.findall(r"[^._]+", param_id))


def _allowed(c: str) -> bool:
    # 分類でも絞るのは、Python のバージョンで isidentifier() の答えが変わる文字（「・」など）があるため
    return ("a" + c).isidentifier() and unicodedata.category(c)[0] in "LNM"


def step_name(text: str, index: int) -> str:
    """段階の名前を Rust の名前にする。Soft Clip → SoftClip、1/4 → _1_4、-6 dB → Minus6DB、C# → CSharp"""
    text = unicodedata.normalize("NFC", text)
    out = ""
    for i, c in enumerate(text):
        between = 0 < i < len(text) - 1 and _allowed(text[i - 1]) and _allowed(text[i + 1])
        if _allowed(c):
            out += c
        elif c in SIGNS and not (SIGNS[c] == "Minus" and between):  # A-B のような「つなぎ」は符号ではない
            out += SIGNS[c]
        else:
            out += " "
    name = unicodedata.normalize("NFC", _joined(out.split()))
    if not name:
        return f"Step{index}"
    return name if name[0].isidentifier() else "_" + name


def literal(text: str) -> str:
    """Rust の文字列。目に見えない文字は、番号で書く"""

    def one(c: str) -> str:
        if c in '\\"':
            return "\\" + c
        if c == "\n":
            return "\\n"
        return c if c == " " or unicodedata.category(c)[0] not in "CZ" else f"\\u{{{ord(c):x}}}"

    return f'"{"".join(map(one, text))}"'
