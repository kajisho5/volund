"""volund new：製品のひな形を作る（docs/spec.md 2 章）"""

from __future__ import annotations

import json
import os
import re
import tempfile
from argparse import ArgumentParser, Namespace
from pathlib import Path

from . import lock, project
from .check import MADE
from .report import USAGE, Report, Stop, t
from .tomlfile import odd, show

TEMPLATE = Path(__file__).with_name("template")


def options(parser: ArgumentParser) -> None:
    about = t(
        "first-blade のような、フォルダの名前。英小文字で始まる、小文字・数字・-",
        "folder name such as first-blade: lower-case letters, digits and -",
    )
    parser.add_argument("name", metavar="NAME", help=about)
    parser.add_argument("--id", metavar="ID", help=t("製品の id。書かなければ com.example.NAME", "product id; com.example.NAME by default"))
    about = t("作者の名前。書かなければ Example Audio", "maker name; Example Audio by default")
    parser.add_argument("--maker", metavar="NAME", default="Example Audio", help=about)


def maker_code(name: str) -> str:
    """作者の 4 文字。Example Audio → Exmp。英数字が足りなければ、名前から計算する"""
    letters = "".join(re.findall("[A-Za-z0-9]", name))
    short = letters[:1].upper() + re.sub("[aeiouAEIOU]", "", letters[1:])[:3].lower()
    return short if len(short) == 4 and short[0].isalpha() else lock.code(name)


def _title(slug: str) -> str:
    return " ".join(word.capitalize() for word in slug.split("-"))


def _good(slug: str) -> bool:
    return re.fullmatch(r"[a-z][a-z0-9]*(-[a-z0-9]+)*", slug) is not None and slug not in MADE and project.PLUGIN["name"].test(_title(slug))


def _used(root: Path) -> bool:
    """もう何かがあるか。中を見られないフォルダも、あるとみなす"""
    try:
        return os.path.lexists(root) and (not root.is_dir() or any(root.iterdir()))
    except OSError:
        return True


def _wrong(report: Report, what: str, found: str, expected: str, example: str) -> None:
    title = t(f"{what} の値が正しくない", f"wrong value for {what}")
    report.problem("usage", title, found=show(found), expected=expected, fix=t(f"{example} のように書く", f"write it like {example}"))


def run(args: Namespace, report: Report) -> None:
    slug = args.name
    product_id = args.id if args.id is not None else f"com.example.{slug}"
    root = args.root / slug
    if not _good(slug):
        near = re.sub("[^a-z0-9]+", "-", re.sub("([a-z0-9])([A-Z])", r"\1-\2", slug).lower()).lstrip("-0123456789").rstrip("-")
        expected = t(
            "英小文字で始まる、小文字・数字・-。64 文字まで。con や build のように、Windows か volund が使う名前は除く",
            "lower-case letters, digits and -, starting with a letter, up to 64 characters; not a name Windows or volund uses, such as con or build",
        )
        _wrong(report, "NAME", slug, expected, next(filter(_good, (near, f"{near}-effect")), "first-blade"))
    else:
        if not project.PLUGIN["id"].test(product_id):
            _wrong(report, "--id", product_id, t(*project.PLUGIN["id"].expected), f"com.example.{slug}")
        if _used(root):
            title = t(f"{slug} がもうあり、空ではない", f"{slug} already exists and is not empty")
            report.problem("usage", title, file=slug, fix=t("別の名前にするか、空のフォルダにする", "choose another name, or empty the folder"))
    if not project.MAKER["name"].test(args.maker) or odd(args.maker):
        _wrong(report, "--maker", args.maker, t(*project.MAKER["name"].expected), '"Example Audio"')
    if report.problems:
        raise Stop(USAGE)

    name = _title(slug)
    cls = name.replace(" ", "")
    if cls in ("Params", "Shape"):  # ひな形の中で、もう使っている名前
        cls += "Effect"
    values = {"ID": product_id, "NAME": name, "CLASS": cls, "FILE": slug.replace("-", "_"), "CODE": maker_code(args.maker)}
    values["MAKER"] = json.dumps(args.maker, ensure_ascii=False)[1:-1]
    names = {"gitignore": ".gitignore", "src/plugin.cpp": f"src/{values['FILE']}.cpp"}
    try:
        # 途中で失敗したら半端に残さないよう、自分だけのフォルダで作ってから移す
        with tempfile.TemporaryDirectory(prefix=f".{slug}.", dir=args.root) as folder:
            work = Path(folder) / slug
            for source in filter(Path.is_file, TEMPLATE.rglob("*")):
                inside = source.relative_to(TEMPLATE).as_posix()
                target = work / names.get(inside, inside)
                target.parent.mkdir(parents=True, exist_ok=True)
                content = re.sub("@([A-Z]+)@", lambda m: values[m[1]], source.read_text(encoding="utf-8"))
                target.write_text(content, encoding="utf-8", newline="\n")
            for name in ("states", "golden"):
                (work / "tests" / name).mkdir(parents=True)
                (work / "tests" / name / ".gitkeep").touch()  # 空のフォルダも git に残す
            lock.update(project.load(work, report), report)
            if root.exists():
                root.rmdir()
            work.rename(root)
    except OSError as e:
        report.problem("file", t(f"{slug} を作れない", f"cannot create {slug}"), why=str(e))
        raise Stop(USAGE) from None

    report.files = {"root": slug, "settings": f"{slug}/{project.FILE}", "source": f"{slug}/src/{values['FILE']}.cpp"}
    report.summary = t(
        f"{slug} を作った。次は: cd {slug} && volund check && volund forge",
        f"created {slug}. next: cd {slug} && volund check && volund forge",
    )
