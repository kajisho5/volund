"""volund.toml の id と文字を、C++ の名前と文字列にする"""

from __future__ import annotations

import re
import unicodedata

KEYWORDS = frozenset(
    """alignas alignof and and_eq asm auto bitand bitor bool break case catch char char8_t char16_t char32_t class
    co_await co_return co_yield compl concept const const_cast consteval constexpr constinit continue decltype default
    delete do double dynamic_cast else enum explicit export extern false float for friend goto if inline int long mutable
    namespace new noexcept not not_eq nullptr operator or or_eq private protected public register reinterpret_cast
    requires return short signed sizeof static static_assert static_cast struct switch template this thread_local throw
    true try typedef typeid typename union unsigned using virtual void volatile wchar_t while xor xor_eq""".split()
)

# 標準のヘッダーが、マクロとして使っている名前。HUGE からは Linux になく、macOS の <cmath> にある
MACROS = frozenset("NULL NAN INFINITY EOF HUGE DOMAIN SING OVERFLOW UNDERFLOW PLOSS TLOSS".split())

SIGNS = {"+": "Plus", "-": "Minus", "\u2212": "Minus", "#": "Sharp", "\u266f": "Sharp", "\u266d": "Flat", "\u221e": "Infinity"}


def usable(name: str) -> bool:
    """C++ の名前にしてよいか。__ の入った名前は、コンパイラのために空けてある"""
    return name not in KEYWORDS | MACROS and "__" not in name


def member(param_id: str) -> str:
    return param_id.replace(".", "_")


def type_name(param_id: str) -> str:
    """段階のあるパラメータの型の名前。filter.type → FilterType"""
    return "".join(part[:1].upper() + part[1:] for part in re.split(r"[._]", param_id))


def _allowed(c: str) -> bool:
    # 分類でも絞るのは、Python のバージョンで isidentifier() の答えが変わる文字（「・」など）があるため
    return ("a" + c).isidentifier() and (c == "_" or unicodedata.category(c)[0] in "LNM")


def step_name(text: str, index: int) -> str:
    """段階の名前を C++ の名前にする。Soft Clip → Soft_Clip、1/4 → _1_4、-6 dB → Minus6_dB、C# → CSharp"""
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
    out = re.sub(r"[ _]+", "_", out).strip("_")
    if not out:
        return f"Step{index}"
    return out if out[0].isidentifier() else "_" + out


def literal(text: str) -> str:
    """C++ の文字列。制御文字は、設定を読むときに断ってあるので、改行しか来ない"""
    # ? も逃がすのは、??= のような 3 文字を、別の文字に置き換えるコンパイラがあるため
    for old, new in (("\\", "\\\\"), ('"', '\\"'), ("\n", "\\n"), ("?", "\\?")):
        text = text.replace(old, new)
    return f'"{text}"'
