"""製品の設定（volund.toml）。書き方の決まりは docs/spec.md 3 章"""

from __future__ import annotations

import difflib
import json
import re
import unicodedata
from dataclasses import dataclass, field, replace
from pathlib import Path

from . import cpp
from .report import USAGE, Report, Stop, t
from .tomlfile import Rule, Source, Table, choice, flag, pattern, show, text, texts

FILE = "volund.toml"
MAX_PARAMS = 1024
FLOAT_MIN, FLOAT_MAX = 1.1754944e-38, 3.4028234e38  # 音の処理には float で渡す。これを超えると、0 か ∞ になる


@dataclass(frozen=True)
class Param:
    id: str
    name: str
    help: str
    unit: str = ""
    min: float = 0.0
    max: float = 1.0
    default: float = 0.0  # 段階のあるものは、何番目か
    steps: tuple[str, ...] = ()  # 空なら連続する値
    curve: str = "lin"
    k: float = 1.0
    min_label: str | None = None
    max_label: str | None = None
    short: tuple[str, ...] = ()
    smooth_ms: float = 20.0
    automate: bool = True
    restart: bool = False
    frame: bool = False  # 共通の枠が受け持つもの（volund.bypass など）


@dataclass(frozen=True)
class Page:
    name: str
    params: tuple[str, ...]


@dataclass(frozen=True)
class Project:
    root: Path  # 製品のフォルダ
    id: str
    name: str
    version: str
    cls: str  # C++ のクラス名
    summary: str
    features: tuple[str, ...]
    maker_name: str
    maker_code: str
    maker_url: str
    formats: tuple[str, ...]
    layouts: tuple[str, ...]
    sidechain: bool
    live: str  # process か bypass
    replay: bool  # 覚えた音を返す仕組みを使うか
    params: tuple[Param, ...]  # Bypass、枠で選んだもの、製品のもの、の順
    pages: tuple[Page, ...]
    raw: dict = field(repr=False, default_factory=dict)  # volund.toml の中身そのまま
    lines: dict = field(repr=False, default_factory=dict)  # パラメータの id → volund.toml の行番号


# 共通の枠のパラメータ（5.3）。bypass は必ず付く
OFF_ON = ("Off", "On")
FRAME_PARAMS = {
    "bypass": Param("volund.bypass", "Bypass", "処理を止めて、元の音をそのまま通す", steps=OFF_ON, frame=True),
    "mix": Param("volund.mix", "Mix", "元の音と、処理した音の混ぜ方", "%", 0.0, 100.0, 100.0, frame=True),
    "output": Param("volund.output", "Output", "最後にかける音量", "dB", -24.0, 24.0, 0.0, frame=True),
    "autogain": Param("volund.autogain", "Auto Gain", "処理の前と後で、聞こえる大きさをそろえる", steps=OFF_ON, frame=True),
    "delta": Param("volund.delta", "Delta", "処理で変わった分だけを聴く", steps=OFF_ON, frame=True),
}

# effect が名乗れる CLAP の分類
FEATURES = """audio-effect analyzer filter phaser equalizer de-esser phase-vocoder granular frequency-shifter pitch-shifter
    distortion transient-shaper compressor expander gate limiter flanger chorus delay reverb tremolo glitch utility
    pitch-correction restoration multi-effects mixing mastering mono stereo""".split()

# 書き方は決まっているが、まだ動かないもの。動くようになったら、ここから消す
NOT_YET = {
    "audio.midi_in": ("MIDI の受け取り", "MIDI input"),
    "audio.live": ("録音スイッチ", "the recording switch"),
    "param.short": ("操作卓の短い表示", "short names on control surfaces"),
    "readout": ("測った値の受け渡し", "readouts"),
    "action": ("画面のボタン", "buttons in the window"),
    "ui": ("画面", "the window"),
    "ai.connect": ("利用者の AI とのつなぎ口", "the connection to the user's AI"),
    "sign": ("署名", "signing"),
    "ship": ("出荷", "shipping"),
    "license": ("ライセンス認証", "licensing"),
}


# ---- 項目の決まり（3.2） -------------------------------------------------------


def _finite(v: float) -> bool:
    return v == 0 or FLOAT_MIN <= abs(v) <= FLOAT_MAX


_FINITE = ("有限の数。0 か、大きさが 1.2e-38〜3.4e38", "a finite number: 0, or between 1.2e-38 and 3.4e38 in size")


def _several(*options: str, default: tuple[str, ...]) -> Rule:
    expected = (f"{'・'.join(options)} から 1 つ以上。重ねない", f"one or more of {', '.join(options)}, without repeats")
    return Rule((list,), expected, json.dumps(default), lambda v: texts(v) and set(v) <= set(options) and len(set(v)) == len(v) > 0, default=default)


def _pair(low: float, high: float, expected: tuple[str, str], example: str, *, rising: bool = False) -> Rule:
    def test(v: list) -> bool:
        return len(v) == 2 and all(type(x) in (int, float) and low <= x <= high for x in v) and (not rising or v[0] <= v[1])

    return Rule((list,), expected, example, test)


def _file_name(name: str) -> bool:
    """先頭の「.」は隠しファイルになる。Windows は、末尾の「.」を落とし、con や nul.x を機器の名前として読む"""
    return re.search(r'[<>:"/\\|?*]|^\.|\.$', name) is None and re.fullmatch(r"(?i)(con|prn|aux|nul|(com|lpt)[0-9¹²³])(\..*)?", name) is None


def _is_check(code: str) -> bool:
    from .temper import CODES  # 上で読むと、temper → check → project と一回りして読めない

    return code in CODES


def _slug(s: str, joint: str) -> str:
    return re.sub(r"[\s_-]+", joint, unicodedata.normalize("NFKC", s).strip().lower())


_PLUGIN_ID = pattern(
    r"[a-z0-9-]+(\.[a-z0-9-]+)+",
    128,
    ("小文字・数字・- を「.」でつないだ逆ドメイン。128 文字まで", "lower-case letters, digits and -, joined by dots, up to 128 characters"),
    "com.example.first-blade",
    need=True,
    code="C02",
    repair=lambda v: _slug(v, "-"),
)
_PLUGIN_NAME = Rule(
    (str,),
    (
        '1〜64 文字。ファイルの名前になるので、< > : " / \\ | ? * と、前後の空白と「.」、con や nul のような Windows の機器の名前は使えない',
        'up to 64 characters. It becomes a file name: none of < > : " / \\ | ? *, no space or dot at either end, no Windows device name such as con or nul',
    ),
    '"First Blade"',
    lambda v: 1 <= len(v) <= 64 and v == v.strip() and _file_name(v),
    need=True,
)
_VERSION = pattern(
    r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}",
    32,
    ("1.2.3 の形", "three numbers, such as 1.2.3"),
    "0.1.0",
    need=True,
    repair=lambda v: v.lstrip("vV") + ".0" * (2 - v.count(".")),
)
_CLASS = Rule(
    (str,),
    ("C++ のクラス名。英字で始まる英数字と _", "a C++ class name"),
    '"FirstBlade"',
    lambda v: len(v) <= 64 and re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", v) is not None and cpp.usable(v),
    need=True,
    repair=lambda v: "".join(w[:1].upper() + w[1:] for w in re.split(r"[\s_-]+", v)),
)
_MAKER_CODE = pattern(
    r"(?=.*[A-Z])[A-Za-z0-9]{4}",
    4,
    ("半角の英数字 4 文字。大文字を 1 つ以上", "4 letters or digits with at least one capital"),
    "Exmp",
    need=True,
    code="C02",
    repair=lambda v: unicodedata.normalize("NFKC", v).capitalize(),
)
_URL = pattern(
    r"https://[^\s\"<>\\]+",
    255,
    ("https:// で始まる URL。255 文字まで", "a URL that starts with https://, up to 255 characters"),
    "https://example.com",
    default="",
    repair=lambda v: "https://" + v.removeprefix("http://"),
)
_PARAM_ID = pattern(
    r"[a-z][a-z0-9_]*(\.[a-z0-9_]+)*",
    64,
    ("英小文字で始まる、小文字・数字・_・「.」。64 文字まで", "lower-case letters, digits, _ and dots, starting with a letter, up to 64"),
    "drive",
    need=True,
    code="C02",
    repair=lambda v: _slug(v, "_"),
)
_HELP = text(200, "何が変わるか、どんなときに使うかを 1 文で", "what changes, or when to use it", need=True, missing="C07", lines=True)
_STEPS = Rule(
    (list,),
    ("2〜128 個の名前。1 つ 32 文字まで", "2 to 128 names of up to 32 characters"),
    '["Soft", "Hard"]',
    lambda v: 2 <= len(v) <= 128 and texts(v, 32),
)
_SHORT = Rule(
    (list,),
    ("1 つ以上の名前を、長い順に。1 つ 32 文字まで", "one or more names, longest first, up to 32 characters each"),
    '["Drive", "Drv"]',
    lambda v: len(v) > 0 and texts(v, 32) and v == sorted(v, key=len, reverse=True),
    default=(),
)
_PAGE_PARAMS = Rule(
    (list,),
    ("1〜8 個のパラメータの id。重ねない", "1 to 8 parameter ids, without repeats"),
    '["drive"]',
    lambda v: 1 <= len(v) <= 8 and texts(v) and len(set(v)) == len(v),
    need=True,
)

PLUGIN = {
    "id": _PLUGIN_ID,
    "name": _PLUGIN_NAME,
    "version": _VERSION,
    "class": _CLASS,
    "kind": choice("effect", default="effect"),
    "summary": text(200, "何をするプラグインかを 1 文で", "what the plug-in does", need=True),
    "features": Rule((list,), ("CLAP の分類を 1 つ以上", "one or more CLAP features"), '["distortion"]', lambda v: texts(v) and len(v) > 0, need=True),
}
MAKER = {"name": text(64, "Example Audio", need=True), "code": _MAKER_CODE, "url": _URL}
FORMAT_NAMES = ("clap", "vst3", "au", "aax")
FORMATS = {"build": _several(*FORMAT_NAMES, default=("clap", "vst3", "au"))}
AUDIO = {
    "layouts": _several("mono", "stereo", default=("mono", "stereo")),
    "sidechain": flag(False),
    "midi_in": flag(False),
    "live": choice("process", "bypass", default="process"),
    "replay": flag(True),
}
FRAME = {key: flag(False) for key in FRAME_PARAMS if key != "bypass"}
PARAM = {
    "id": _PARAM_ID,
    "name": text(32, "Drive", need=True),
    "help": _HELP,
    "min": Rule((int, float), _FINITE, "0.0", _finite),
    "max": Rule((int, float), _FINITE, "24.0", _finite),
    "default": Rule((int, float, str), ("有限の数か、段階の名前", "a finite number, or the name of a step"), "6.0", lambda v: type(v) is str or _finite(v)),
    "steps": _STEPS,
    "curve": choice("lin", "log", "skew", "symlog", "fader", default="lin"),
    "k": Rule((int, float), ("0 より大きい有限の数", "a finite number above 0"), "2.0", lambda v: v > 0 and _finite(v)),
    "unit": text(16, "dB", default=""),
    "min_label": text(32, "Off"),
    "max_label": text(32, "Max"),
    "short": _SHORT,
    "smooth_ms": Rule((int, float), ("0〜1000 の数", "a number from 0 to 1000"), "20", lambda v: 0 <= v <= 1000, default=20.0),
    "automate": flag(True),
    "restart": flag(False),
}
PAGE = {"name": text(32, "Main", need=True), "params": _PAGE_PARAMS}
READOUT = {
    "id": replace(_PARAM_ID, example='"gr"'),
    "name": text(32, "Gain Reduction", need=True),
    "unit": text(16, "dB", default=""),
    "kind": choice("value", "gain-reduction", default="value"),
}
ACTION = {
    "id": replace(_PARAM_ID, example='"learn"'),
    "name": text(32, "Learn", need=True),
    "help": _HELP,
    "thread": choice("audio", "main", need=True),
}
UI = {
    "size": _pair(200, 4000, ("[幅, 高さ]。どちらも 200〜4000", "[width, height], from 200 to 4000"), "[560, 320]"),
    "engine": choice("auto", "light", "web", default="auto"),
    "zoom": _pair(1, 1000, ("[下限, 上限]。小さい順に、1〜1000 %", "[lowest, highest] in %, from 1 to 1000"), "[75, 200]", rising=True),
}
ALLOW = {
    "check": Rule((str,), ("検査の番号", "a check code"), '"S01"', _is_check, need=True),
    "value": Rule((int, float, str), ("ゆるめたあとの基準。数なら有限", "the relaxed limit; a finite one if it is a number"), "-100", lambda v: type(v) is str or _finite(v), need=True),
    "reason": text(200, "ゆるめる理由", "why it is relaxed", need=True),
}
AI = {"connect": flag(True)}

TABLES = {"plugin": PLUGIN, "maker": MAKER, "formats": FORMATS, "audio": AUDIO, "frame": FRAME, "ui": UI, "ai": AI}
OTHERS = ("param", "page", "readout", "action", "temper", "sign", "ship", "license")


# ---- 項目どうしの決まり --------------------------------------------------------


class _Names:
    """道具が作る C++ の名前。予約語と重なりを見つける"""

    def __init__(self) -> None:
        self.types = dict.fromkeys(("Params", "volund", "volund_gen", "std"), t("VOLUND か標準ライブラリの名前", "a name VOLUND or the standard library uses"))
        self.members: dict[str, str] = {}

    def take(self, table: Table, key: str, name: str, owners: dict[str, str]) -> None:
        found, label = show(table.data[key]), table.label(key)
        if not cpp.usable(name):
            title = t(f"{label} が、C++ の名前にできない", f"{label} cannot be used as a C++ name")
            why = t(f"C++ では {name} になる。C++ がほかの意味で使う名前か、_ が 2 つ続く名前", f"it becomes {name}, which C++ reserves")
        elif name in owners:
            title = t(f"{label} の、C++ での名前が重なる", f"{label} clashes with another C++ name")
            why = t(f"C++ では {name} になる。{owners[name]} と同じ", f"it becomes {name}, the same as {owners[name]}")
        else:
            owners[name] = found
            return
        table.bad(key, title, code="C02", found=found, why=why, fix=t("別の名前にする", "choose another name"))


def _check_features(plugin: Table, found: list[str], layouts: list[str] | None) -> None:
    for i, name in enumerate(found):
        near = difflib.get_close_matches(name, FEATURES, 1)
        if name in found[:i]:
            title = t(f"分類が重なっている：{name}", f"repeated feature: {name}")
            fix = t("片方を消す", "remove one of them")
        elif name in ("mono", "stereo") and layouts is not None and name not in layouts:
            title = t(f"分類の {name} が、audio.layouts と合わない", f"feature {name} does not match audio.layouts")
            fix = t(f"{name} を消す。audio.layouts から決まるので、書かなくてよい", f"remove {name}; it is taken from audio.layouts")
        elif name in FEATURES or re.fullmatch(r"[a-z0-9-]+:[a-z0-9-]+", name):  # 「名前空間:分類」は、CLAP が自由に認めている
            continue
        else:
            title = t(f"effect に使えない分類：{name}", f"not a feature of an effect: {name}")
            fix = t(f"{near[0]} の書き間違いなら直す", f"did you mean {near[0]}?") if near else t("使える分類から選ぶ", "pick a known feature")
        plugin.bad("features", title, found=show(found), expected=t("使える分類：", "known features: ") + " ".join(FEATURES), fix=fix)


def _as_typed(s: str) -> str:
    """ランタイムが、打ち込まれた文字を段階に戻すときの見分け方（src/runtime/values.cpp の normalized）"""
    half = {c: c - 0xFEE0 for c in range(0xFF01, 0xFF5F)} | {0x2212: "-", 0x3000: " "}
    return s.translate(half).strip().lower()


def _check_steps(table: Table, steps: list[str]) -> None:
    typed: dict[str, str] = {}
    names: dict[str, str] = {}
    for i, step in enumerate(steps):
        name = cpp.step_name(step, i)
        fix = t("片方の名前を変える", "rename one of them")
        if _as_typed(step) in typed:
            title = t(f"段階の名前が重なっている：{typed[_as_typed(step)]} と {step}", f"repeated step name: {typed[_as_typed(step)]} and {step}")
            why = t("大文字と小文字、全角と半角は区別しない", "upper and lower case count as the same")
        elif name in names:
            title = t(f"段階の、C++ での名前が重なる：{names[name]} と {step}", f"steps with the same C++ name: {names[name]} and {step}")
            why = t(f"C++ では、どちらも {name} になる", f"both become {name}")
        elif not cpp.usable(name):
            title = t(f"段階の名前が、C++ の名前にできない：{step}", f"step name cannot be used in C++: {step}")
            why = t(f"C++ は、{name} をほかの意味で使う", f"C++ uses {name} for something else")
            fix = t(f"{step.capitalize()} のように変える", f"rename it, for example {step.capitalize()}")
        else:
            typed[_as_typed(step)] = names[name] = step
            continue
        table.bad("steps", title, found=show(step), expected=t("1 つごとに違う名前", "a different name for each step"), why=why, fix=fix)


def _stepped(table: Table, v: dict) -> dict:
    """段階のあるパラメータの、値の決まり"""
    for key in ("min", "max", "curve", "k", "unit", "min_label", "max_label", "smooth_ms"):
        if key in table.data:
            title = t(f"段階のあるパラメータに {table.label(key)} は使えない", f"{table.label(key)} cannot be used together with steps")
            fix = t(f"{key} を消す。連続する値にするなら steps を消す", f"remove {key}, or remove steps for a continuous value")
            table.bad(key, title, found=show(table.data[key]), fix=fix)
    steps, default = v["steps"], v["default"]
    if steps is None:
        return {}
    _check_steps(table, steps)
    if "default" in table.data and default is not None and default not in steps:
        near = difflib.get_close_matches(str(default), steps, 1) or steps
        title = t(f"{table.label('default')} が、段階の名前にない", f"{table.label('default')} is not one of the steps")
        fix = t(f"default = {show(near[0])} のように書く", f"write it like default = {show(near[0])}")
        table.bad("default", title, found=show(default), expected=show(steps), fix=fix)
    return {"steps": tuple(steps), "default": float(steps.index(default)) if default in steps else 0.0}


def _continuous(table: Table, v: dict) -> dict:
    """連続するパラメータの、値の決まり（5.1）"""
    low, high, default, curve, k, unit = (v[key] for key in ("min", "max", "default", "curve", "k", "unit"))
    for key in ("min", "max", "default"):
        if key not in table.data:
            table.lack(key, PARAM[key], ("。段階のある値なら steps を書く", ", or steps for a stepped value"))
    if isinstance(default, str):
        title = t(f"{table.label('default')} は数で書く", f"{table.label('default')} must be a number")
        fix = t("default = 6.0 のように書く。段階のある値なら steps も書く", "write it like default = 6.0, or add steps")
        table.bad("default", title, found=show(default), expected=t(*PARAM["min"].expected), fix=fix)
        default = None
    if curve == "skew" and "k" not in table.data:
        table.lack("k", PARAM["k"], ("。大きいほど、小さい値を細かく動かせる", "; a larger k gives finer control near min"))
    if curve in ("lin", "log", "fader") and "k" in table.data:
        title = t(f"curve が {curve} のとき、{table.label('k')} は使えない", f"{table.label('k')} cannot be used when curve is {curve}")
        table.bad("k", title, found=show(table.data["k"]), fix=t("k を消すか、curve を直す", "remove k, or correct curve"))
    if low is not None and high is not None:
        span = f"min = {show(low)}, max = {show(high)}"
        if not low < high:
            title = t(f"{table.label('min')} が max より小さくない", f"{table.label('min')} is not below max")
            table.bad("min", title, found=span, expected="min < max", fix=t("正しい範囲に直す", "correct the range"))
        elif curve == "log" and low <= 0:
            title = t(f"curve が log のとき、{table.label('min')} は 0 より大きくする", f"{table.label('min')} must be above 0 when curve is log")
            fix = t("min を 0 より大きくするか、curve を skew か symlog にする", "raise min above 0, or use skew or symlog")
            table.bad("min", title, found=span, expected="min > 0", fix=fix)
        elif curve == "symlog" and low != -high:
            title = t(f"curve が symlog のとき、{table.label('min')} は max の符号を変えた数にする", f"{table.label('min')} must be -max when curve is symlog")
            table.bad("min", title, found=span, expected=f"min = {show(-high)}", fix=t("0 をはさんで同じ広さにする", "make the range symmetric around 0"))
        elif curve == "fader" and (low, high, unit) != (-100, 10, "dB"):
            title = t("curve が fader のとき、範囲は決まっている", "the range is fixed when curve is fader")
            fix = t("正しい値のとおりに書く。ほかの範囲なら lin を使う", "use these values, or lin for another range")
            table.bad("curve", title, found=f"{span}, unit = {show(unit)}", expected='min = -100, max = 10, unit = "dB"', fix=fix)
        elif default is not None and not low <= default <= high:
            title = t(f"{table.label('default')} が範囲の外", f"{table.label('default')} is out of range")
            fix = t("範囲の中の値にする", "use a value inside the range")
            table.bad("default", title, found=show(default), expected=show(low) + t("〜", " to ") + show(high), fix=fix)
    if None in (low, high, default):
        return {}
    k = k or (2000 if curve == "symlog" else 1)
    label = v["min_label"] or ("Off" if curve == "fader" else None)  # fader の左端は無音
    return {"min": float(low), "max": float(high), "default": float(default), "k": float(k), "min_label": label}


def _param(table: Table, names: _Names, lines: dict[str, int | None]) -> Param | None:
    source, before = table.source, table.source.errors
    v = table.read(PARAM)
    v |= (_stepped if "steps" in table.data else _continuous)(table, v)
    if v["id"] is None:
        return None
    if v["id"] in lines:
        title = t(f"id が重なっている：{v['id']}", f"repeated id: {v['id']}")
        why = t(f"{lines[v['id']]} 行目と同じ", f"the same as line {lines[v['id']]}")
        table.bad("id", title, code="C02", found=show(v["id"]), why=why, fix=t("片方の id を変える", "change one of them"))
        return None
    lines[v["id"]] = table.line("id")
    if v["id"].split(".")[0] == "volund":
        title = t("volund で始まる id は、共通の枠が使う", "ids that start with volund belong to the frame")
        fix = t("別の id にする。Mix や Output が要るなら [frame] で選ぶ", "choose another id; pick Mix or Output in [frame]")
        table.bad("id", title, code="C02", found=show(v["id"]), fix=fix)
    names.take(table, "id", cpp.member(v["id"]), names.members)
    if "steps" in table.data:
        names.take(table, "id", cpp.type_name(v["id"]), names.types)
    if source.errors > before:
        return Param(v["id"], "", "")  # 形だけ。ページから指されたときに「ない」と言わないため
    if v["restart"]:
        if table.data.get("automate") is True:
            title = t(f"{table.label('restart')} が true のつまみは、自動化できない", f"a parameter with {table.label('restart')} = true cannot be automated")
            why = t("変わるたびに、ホストが音を止めて始め直すため", "the host stops and restarts the sound each time it changes")
            table.bad("automate", title, found="true", expected="false", why=why, fix=t("automate の行を消す", "remove the automate line"))
        v["automate"] = False
    v["smooth_ms"] = float(v["smooth_ms"])
    return Param(**{key: tuple(x) if isinstance(x, list) else x for key, x in v.items() if x is not None})


def _pages(tables: list[Table], params: tuple[Param, ...]) -> tuple[Page, ...]:
    if not tables:  # 自動。製品のものを先に並べ、ホストが別に出す Bypass は外す
        ids = [p.id for p in params if not p.frame] + [p.id for p in params[1:] if p.frame]
        return tuple(Page(f"Main {at // 8 + 1}" if at else "Main", tuple(ids[at : at + 8])) for at in range(0, len(ids), 8))
    ids = [p.id for p in params]
    pages = []
    for table in tables:
        v = table.read(PAGE)
        for name in v["params"] or ():
            if name in ids:
                continue
            key, near = name.removeprefix("volund."), difflib.get_close_matches(name, ids, 1)
            if name != key and key in FRAME:
                fix = t(f"[frame] に {key} = true と書く", f"write {key} = true in [frame]")
            elif near:
                fix = t(f"{near[0]} の書き間違いなら直す", f"did you mean {near[0]}?")
            else:
                fix = t("この id を消すか、[[param]] を足す", "remove it, or add a [[param]]")
            title = t(f"ページに、ないパラメータがある：{name}", f"the page names a parameter that does not exist: {name}")
            table.bad("params", title, found=show(name), fix=fix)
        pages.append(Page(v["name"] or "", tuple(v["params"] or ())))
    return tuple(pages)


def _check_ids(tables: list[Table], rules: dict[str, Rule]) -> None:
    """readout と action。まだ動かないので、書き方だけを確かめる"""
    seen: set[str] = set()
    for table in tables:
        name = table.read(rules)["id"]
        if name in seen:
            title = t(f"id が重なっている：{name}", f"repeated id: {name}")
            table.bad("id", title, code="C02", found=show(name), fix=t("片方の id を変える", "change one of them"))
        seen |= {name} - {None}


def load(root: Path, report: Report) -> Project:
    """volund.toml を読んで確かめる。問題は全部集めて report に入れ、エラーが 1 つでもあれば Stop(USAGE) を投げる"""
    before = len(report.problems)
    try:
        raw = (root / FILE).read_bytes()
    except OSError as e:
        report.summary = t(f"{FILE} を読めない", f"cannot read {FILE}")
        why, fix = str(e), None
        if isinstance(e, FileNotFoundError):
            report.summary, why = t(f"{FILE} がない", f"{FILE} not found"), None
            fix = t(
                "製品のフォルダで実行するか、-C で指定する。新しく作るなら volund new <名前>",
                "run it in the product folder, use -C, or create a product with volund new <name>",
            )
        report.problem("C01", report.summary, file=FILE, found=str(root.resolve()), why=why, fix=fix)
        raise Stop(USAGE) from None
    source = Source(FILE, raw, report, code="C01")
    source.later, source.homes = dict(NOT_YET), TABLES

    top = Table(source)
    top.unknown((*TABLES, *OTHERS))
    tables = {key: top.table(key) for key in TABLES}
    p, m, f, a, frame = (tables[key].read(TABLES[key]) for key in ("plugin", "maker", "formats", "audio", "frame"))
    _check_features(tables["plugin"], p["features"] or [], a["layouts"])
    names, lines = _Names(), {}
    if p["class"] is not None:
        names.take(tables["plugin"], "class", p["class"], names.types)

    listed = top.tables("param")
    if len(listed) > MAX_PARAMS:
        title = t(f"パラメータが多すぎる（{len(listed)} 個）", f"too many parameters ({len(listed)})")
        expected = t(f"{MAX_PARAMS} 個まで", f"up to {MAX_PARAMS}")
        listed[MAX_PARAMS].bad(None, title, found=str(len(listed)), expected=expected, fix=t("ここから後ろを減らす", "remove some from here on"))
    own = [_param(table, names, lines) for table in listed]
    params = (FRAME_PARAMS["bypass"], *(FRAME_PARAMS[key] for key in FRAME if frame[key]), *(x for x in own if x is not None))
    pages = _pages(top.tables("page"), params)

    _check_ids(top.tables("readout"), READOUT)
    _check_ids(top.tables("action"), ACTION)
    for key in ("ui", "ai"):
        tables[key].read(TABLES[key])
    temper = top.table("temper")
    temper.unknown(("allow",))
    for table in temper.tables("allow"):
        table.read(ALLOW)
    for key in ("sign", "ship", "license"):
        top.wait(key)

    report.problems[before:] = sorted(report.problems[before:], key=lambda q: q["where"].get("line", 0))
    if source.errors:
        report.summary = t(f"{FILE} に直す所が {source.errors} ある", f"{source.errors} error(s) in {FILE}")
        raise Stop(USAGE)
    return Project(
        root=root,
        id=p["id"],
        name=p["name"],
        version=p["version"],
        cls=p["class"],
        summary=p["summary"],
        features=tuple(p["features"]),
        maker_name=m["name"],
        maker_code=m["code"],
        maker_url=m["url"],
        formats=tuple(f["build"]),
        layouts=tuple(a["layouts"]),
        sidechain=a["sidechain"],
        live=a["live"],
        replay=a["replay"],
        params=params,
        pages=pages,
        raw=source.data,
        lines=lines,
    )
