"""volund コマンドの入口。共通の指定を読み、コマンドごとのモジュールに渡し、結果と終了コードを出す（docs/spec.md 13・14 章）

コマンドのモジュールは、次の 2 つを持つ。
  options(parser)       そのコマンドだけの指定を足す
  run(args, report)     仕事をする。戻り値は終了コード。None なら report.ok で 0 か 1
args.root が製品のフォルダ（-C の先に移ってから呼ぶので、今いるフォルダと同じ）。--json と --quiet は、run が気にしなくてよい
"""

from __future__ import annotations

import argparse
import contextlib
import difflib
import importlib
import io
import os
import re
import signal
import sys
import traceback
from collections.abc import Callable, Sized
from pathlib import Path

from . import VERSION
from .report import FAILED, OK, STOPPED, USAGE, Report, Stop, set_language, t

COMMANDS = {
    "new": ("製品のひな形を作る", "create a new product"),
    "check": ("設定と番号を確かめる", "check settings and ids"),
    "forge": ("ビルドする", "build every format"),
    "live": ("DAW を開いたまま差し替えながら開発する", "develop with the DAW open"),
    "temper": ("検査する", "test the plug-in"),
    "listen": ("音を測る", "measure the sound"),
    "look": ("画面を画像にする", "render the window to an image"),
    "explain": ("検査の番号の、原因と直し方を出す", "explain a check code"),
    "mcp": ("AI アプリとつなぐ", "connect to an AI app"),
    "seal": ("署名する", "sign and notarize"),
    "ship": ("配布物を作る", "make the files to hand out"),
    "doctor": ("足りない道具を調べる", "look for missing tools"),
}
ALIASES = {"build": "forge", "dev": "live", "test": "temper", "sign": "seal", "release": "ship"}

# argparse が出す英語の、日本語
_ARGPARSE = (
    (r"unrecognized arguments: (.+)", r"知らない指定がある：\1"),
    (r"the following arguments are required: (.+)", r"足りない指定がある：\1"),
    (r"argument (.+): expected one argument", r"\1 に値がない"),
    (r"argument (.+): expected at least one argument", r"\1 に値がない"),
    (r"argument (.+): invalid choice: (.+) \(choose from (.+)\)", r"\1 に \2 は使えない。使えるのは \3"),
    (r"argument (.+): invalid \w+ value: (.+)", r"\1 に \2 は使えない"),
    (r"argument (.+): not allowed with argument (.+)", r"\1 と \2 は一緒に使えない"),
    (r"argument (.+): ignored explicit argument (.+)", r"\1 に値は付けられない：\2"),
    (r"ambiguous option: (.+) could match (.+)", r"\1 だけでは決まらない。候補は \2"),
)


class _Formatter(argparse.RawDescriptionHelpFormatter):
    def add_usage(self, usage, actions, groups, prefix=None):
        super().add_usage(usage, actions, groups, t("使い方: ", "usage: "))


class _Parser(argparse.ArgumentParser):
    """使い方の誤りを、自分で終わらずに Report へ入れる"""

    def __init__(self, report: Report, **more) -> None:
        super().__init__(add_help=False, allow_abbrev=False, formatter_class=_Formatter, **more)
        self.color = self.suggest_on_error = False  # 新しい Python が足す、色と英語の文を止める
        self.report = report
        self._positionals.title, self._optionals.title = t("引数", "arguments"), t("指定", "options")
        common = self.add_argument_group(t("共通の指定", "common options"))
        skip = argparse.SUPPRESS  # コマンドの前と後ろのどちらに書いても、書かなかったほうで消されないように
        common.add_argument("-h", "--help", action="store_true", default=skip, help=t("使い方を出す", "show this help"))
        common.add_argument("--json", action="store_true", default=skip, help=t("結果を JSON で出す", "print the result as JSON"))
        common.add_argument("--quiet", action="store_true", default=skip, help=t("うまくいったときは何も出さない", "print nothing on success"))
        common.add_argument("--lang", choices=("ja", "en"), default=skip, help=t("表示の言語", "language of the messages"))
        common.add_argument("-C", metavar="DIR", dest="folder", default=skip, help=t("先にこのフォルダへ移る", "change to this folder first"))

    def error(self, message: str) -> None:
        for form, ja in _ARGPARSE:
            if m := re.fullmatch(form, message):
                message = t(m.expand(ja), message)
                break
        self.report.problem("usage", message, fix=t(f"使い方を見る：{self.prog} --help", f"see {self.prog} --help"))
        raise Stop(USAGE)


def _top(report: Report) -> _Parser:
    width = max(map(len, COMMANDS))
    listed = "\n".join(f"  {name:<{width}}  {t(*about)}" for name, about in COMMANDS.items())
    parser = _Parser(
        report,
        prog="volund",
        usage=t("volund [共通の指定] <コマンド> [指定]", "volund [common options] <command> [options]"),
        description=t("オーディオプラグインを作り、検査する。", "Build and test audio plug-ins."),
        epilog=t("コマンド:", "commands:")
        + f"\n{listed}\n\n"
        + t("コマンドごとの使い方: volund <コマンド> --help", "for each command: volund <command> --help"),
    )
    parser.add_argument("--version", action="store_true", help=t("バージョンを出す", "show the version"))
    parser.add_argument("command", nargs="?", help=argparse.SUPPRESS)
    parser.add_argument("rest", nargs=argparse.REMAINDER, help=argparse.SUPPRESS)
    return parser


def _module(name: str, report: Report):
    try:
        return importlib.import_module(f"volund.{name}")
    except ModuleNotFoundError as e:
        if e.name != f"volund.{name}":
            raise
    report.summary = t(f"volund {name} は、まだ作っていない", f"volund {name} is not implemented yet")
    report.problem("usage", report.summary)
    raise Stop(USAGE)


def _run(argv: list[str], args: argparse.Namespace, report: Report, stopped: Sized) -> int | None:
    parser = _top(report)
    parser.parse_args(argv, args)
    name = args.command
    if "version" in args and args.version:
        report.text = f"volund {VERSION}"
        return OK
    if name is None:
        report.text = report.extra["help"] = parser.format_help()
        if "help" in args:
            return OK
        parser.error("the following arguments are required: command")
    name = report.command = ALIASES.get(name, name)
    if name not in COMMANDS:
        near = difflib.get_close_matches(name, [*COMMANDS, *ALIASES], 1)
        fix = t(f"volund {near[0]} の書き間違いなら直す", f"did you mean volund {near[0]}?") if near else t("一覧を見る：volund --help", "see volund --help")
        report.problem("usage", t(f"知らないコマンド：{name}", f"unknown command: {name}"), fix=fix)
        raise Stop(USAGE)
    module = _module(name, report)
    parser = _Parser(report, prog=f"volund {name}", description=t(*COMMANDS[name]))
    module.options(parser)
    if "help" in args or {"-h", "--help"} & set(args.rest):  # 読む前に見る。足りない指定があっても、使い方は出す
        report.text = report.extra["help"] = parser.format_help()
        return OK
    parser.parse_args(args.rest, args)
    folder = args.folder if "folder" in args else "."
    try:
        os.chdir(folder)
        args.root = Path.cwd()  # 今いるフォルダが消されていると、失敗する
    except OSError as e:
        report.problem("usage", t(f"フォルダを開けない：{folder}", f"cannot open the folder {folder}"), why=str(e))
        raise Stop(USAGE) from None
    on_stop(_interrupt)
    if stopped:
        _interrupt()
    with contextlib.redirect_stdout(sys.stderr):  # 標準出力は、最後に出す結果だけに使う
        return module.run(args, report)


def _language(argv: list[str]) -> str:
    """指定を読む前の誤りも、頼まれた言語で出すため、先に --lang だけを見る"""
    lang = "ja"
    for word, after in zip(argv, [*argv[1:], ""]):
        if word == "--lang":
            word = f"--lang={after}"
        if word in ("--lang=ja", "--lang=en"):
            lang = word[-2:]
    return lang


def _attempt(argv: list[str], args: argparse.Namespace, report: Report, stopped: Sized) -> None:
    """動かして、終わり方を report に入れる"""
    try:
        code = _run(argv, args, report, stopped)
        report.code = code if code is not None else OK if report.ok else FAILED
    except Stop as stop:
        report.code = stop.code
    except Exception as e:
        traceback.print_exc()
        report.code = FAILED
        found = f"{type(e).__name__}: {e}"
        report.problem("internal", t(f"volund の中で、思わぬ失敗が起きた：{found}", f"volund failed unexpectedly: {found}"))
        report.summary = t("volund の不具合の可能性がある", "this may be a bug in volund")


def on_stop(handler: Callable | int) -> None:
    """Ctrl+C と、外からの停止のときにすること"""
    for number in (signal.SIGINT, signal.SIGTERM):
        signal.signal(number, handler)


def _interrupt(*_) -> None:
    on_stop(signal.SIG_IGN)  # 止めるのは 1 回だけ。片付けと、結果を出すことは、最後までする
    raise KeyboardInterrupt


def main(argv: list[str] | None = None, stopped: Sized = ()) -> int:
    """stopped は、止めるように言われたら空でなくなるもの。コマンドが動き始めるまでは、そこに記録だけしてある"""
    argv = sys.argv[1:] if argv is None else argv
    for stream in (sys.stdout, sys.stderr):
        if isinstance(stream, io.TextIOWrapper):  # Windows の端末でも日本語を落とさない
            stream.reconfigure(encoding="utf-8", errors="backslashreplace")
    set_language(_language(argv))
    report, args = Report("volund"), argparse.Namespace()
    try:
        _attempt(argv, args, report, stopped)
        on_stop(signal.SIG_IGN)
    except KeyboardInterrupt:
        report.code, report.summary = STOPPED, t("途中で止めた", "stopped")
    try:
        report.show(as_json="json" in args or "--json" in argv, quiet="quiet" in args, log=Path("build", "log", f"{report.command}.txt"))
        print(end="", flush=True)  # ためた分を、ここで出し切る
    except OSError as e:
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())  # 終わるときに、もう一度書いて失敗しないように
        if not isinstance(e, BrokenPipeError):  # 「| head」などで、読む側が先に閉じただけなら、何も言わない
            with contextlib.suppress(OSError):
                print(t(f"volund: 結果を書き出せない：{e}", f"volund: cannot write the result: {e}"), file=sys.stderr)
            return report.code or FAILED
    return report.code
