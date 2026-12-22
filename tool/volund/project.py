"""製品の設定（volund.toml）を読んだ結果の入れ物"""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path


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
    params: tuple[Param, ...]  # Bypass、枠で選んだもの、製品のもの、の順
    pages: tuple[Page, ...]
    raw: dict = field(repr=False, default_factory=dict)  # volund.toml の中身そのまま
