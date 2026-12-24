"""build/volund.rs を作る。製品の volund::params!() が取り込むコードで、形は src/glue.rs に合わせる"""

from __future__ import annotations

from .lock import FILE as LOCK
from .lock import Lock
from .project import FILE, Param, Project
from .rust import literal, member, step_name, type_name

# CLAP の分類 → VST3 の分類。ここにない分類は、VST3 に近いものがないので「Fx」だけになる
VST3_FEATURES = {
    "analyzer": "Analyzer",
    "filter": "Filter",
    "equalizer": "EQ",
    "phaser": "Modulation",
    "flanger": "Modulation",
    "chorus": "Modulation",
    "tremolo": "Modulation",
    "frequency-shifter": "Modulation",
    "pitch-shifter": "Pitch Shift",
    "pitch-correction": "Pitch Shift",
    "distortion": "Distortion",
    "de-esser": "Dynamics",
    "transient-shaper": "Dynamics",
    "compressor": "Dynamics",
    "expander": "Dynamics",
    "gate": "Dynamics",
    "limiter": "Dynamics",
    "delay": "Delay",
    "reverb": "Reverb",
    "utility": "Tools",
    "mixing": "Tools",
    "restoration": "Restoration",
    "mastering": "Mastering",
}
CURVES = {"lin": "Lin", "log": "Log", "skew": "Skew", "symlog": "SymLog", "fader": "Fader"}


def clap_features(project: Project) -> list[str]:
    return list(dict.fromkeys(("audio-effect", *project.features, *sorted(project.layouts, reverse=True))))  # stereo が先


def vst3_features(project: Project) -> str:
    names = ["Fx", *(VST3_FEATURES[f] for f in project.features if f in VST3_FEATURES)]
    if len(project.layouts) == 1:  # 片方だけのとき、VST3 では分類にも書く
        names.append(project.layouts[0].capitalize())
    return "|".join(dict.fromkeys(names))


def fingerprint(data: bytes) -> int:
    """FNV-1a（64 ビット）。src/glue.rs の fingerprint() と同じ計算"""
    x = 0xCBF29CE484222325
    for byte in data:
        x = (x ^ byte) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
    return x


def _bool(value: bool) -> str:
    return "true" if value else "false"


def _some(value: str | None) -> str:
    return "None" if value is None else f"Some({literal(value)})"


def _names(steps: tuple[str, ...]) -> list[str]:
    return [step_name(step, i) for i, step in enumerate(steps)]


def _about(p: Param) -> list[str]:
    """IDE で、つまみの名前に合わせると出る説明"""
    span = "" if p.steps else f"（{p.min:g}〜{p.max:g}{' ' if p.unit else ''}{p.unit}）"
    return [f"    /// {line}" for line in f"{p.name}{span}：{p.help}".split("\n")]


def _steps(p: Param) -> list[str]:
    name, names = type_name(p.id), _names(p.steps)
    lines = [f"/// {p.name} の段階", "#[allow(non_camel_case_types)]", "#[derive(Clone, Copy, Debug, PartialEq, Eq)]", f"pub enum {name} {{"]
    for step, text in zip(names, p.steps, strict=True):
        lines += [f"    /// {text}", f"    {step},"]
    return [*lines, "}", ""]


def _index(p: Param) -> list[str]:
    arms = [f"                {i} => Self::{name}," for i, name in enumerate(_names(p.steps)[:-1])]
    return [
        f"    impl volund::Steps for {type_name(p.id)} {{",
        "        fn from_index(index: usize) -> Self {",
        "            match index {",
        *arms,
        f"                _ => Self::{_names(p.steps)[-1]},",
        "            }",
        "        }",
        "        fn index(self) -> usize {",
        "            self as usize",
        "        }",
        "    }",
        "",
    ]


def _info(p: Param, n: int, slot: int | None) -> str:
    low, high, k, smooth, curve = (0.0, len(p.steps) - 1.0, 1.0, 0.0, "Step") if p.steps else (p.min, p.max, p.k, p.smooth_ms, CURVES[p.curve])
    fields = {
        "n": n,
        "id": literal(p.id),
        "name": literal(p.name),
        "help": literal(p.help),
        "unit": literal(p.unit),
        "min": repr(low),
        "max": repr(high),
        "default": repr(p.default),
        "k": repr(k),
        "smooth_ms": repr(smooth),
        "curve": f"Curve::{curve}",
        "automate": _bool(p.automate),
        "restart": _bool(p.restart),
        "min_label": _some(p.min_label),
        "max_label": _some(p.max_label),
        "steps": f"&[{', '.join(map(literal, p.steps))}]",
        "slot": "None" if slot is None else f"Some({slot})",
    }
    return f"                ParamInfo {{ {', '.join(f'{key}: {value}' for key, value in fields.items())} }},"


def _guard(project: Project) -> list[str]:
    """設定だけ直して、cargo や IDE から直接ビルドすると、古いつまみのまま動く。それをコンパイルで止める"""
    return [
        "    const _: () = assert!(",
        f'        fingerprint(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/{FILE}"))) == {fingerprint(project.data):#x},',
        f'        "{FILE} が変わっている。volund forge で build/volund.rs を作り直す"',
        "    );",
        "",
    ]


def code(project: Project, lock: Lock) -> str:
    own = [p for p in project.params if not p.frame]
    slots = {p.id: i for i, p in enumerate(own)}
    # ホストに見せる順番は番号の順。volund.toml を並べ替えても、ホストの中では動かない
    params = sorted(project.params, key=lambda p: lock.numbers[p.id])

    lines = [f"// {FILE} と {LOCK} から volund が作った。人は直さない", ""]
    for p in own:
        if p.steps:
            lines += _steps(p)
    lines += ["/// つまみの値", "#[allow(non_snake_case)]", "pub struct Params {"]
    kinds = {p.id: f"Choice<{type_name(p.id)}>" if p.steps else "Level" if p.unit == "dB" else "Range" for p in own}
    for p in own:
        lines += [*_about(p), f"    pub {member(p.id)}: volund::{kinds[p.id]},"]
    lines += ["}", "", "const _: () = {", "    use volund::glue::{Curve, Knobs, ParamInfo, PluginInfo, Seat, fingerprint};", ""]
    lines += _guard(project)
    for p in own:
        if p.steps:
            lines += _index(p)

    about = {
        "id": project.id,
        "name": project.name,
        "version": project.version,
        "summary": project.summary,
        "vendor": project.maker_name,
        "url": project.maker_url,
        "au_type": lock.au_type,
        "au_subtype": lock.au_subtype,
        "au_maker": project.maker_code,
    }
    flags = {"mono": "mono" in project.layouts, "stereo": "stereo" in project.layouts, "sidechain": project.sidechain}
    flags |= {"live_bypass": project.live == "bypass", "replay": project.replay}
    lines += [
        "    impl Knobs for Params {",
        "        const INFO: &'static PluginInfo = &PluginInfo {",
        *(f"            {key}: c{literal(value)}," for key, value in about.items()),
        f"            features: &[{', '.join(f'c{literal(name)}' for name in clap_features(project))}],",
        f"            vst3_features: {literal(vst3_features(project))},",
        f"            vst3_id: [{', '.join(f'0x{byte:02x}' for byte in bytes.fromhex(lock.vst3))}],",
        "            params: &[",
        *(_info(p, lock.numbers[p.id], slots.get(p.id)) for p in params),
        "            ],",
        "            pages: &[",
        *(
            f"                volund::glue::PageInfo {{ name: {literal(page.name)}, params: &[{', '.join(str(lock.numbers[i]) for i in page.params)}] }},"
            for page in project.pages
        ),
        "            ],",
        *(f"            {key}: {_bool(value)}," for key, value in flags.items()),
        "        };",
        "        fn new() -> Self {",
        "            Params {",
        *(f"                {member(p.id)}: volund::{kinds[p.id].partition('<')[0]}::new({slots[p.id]})," for p in own),
        "            }",
        "        }",
        "        fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {",
        *(f"            visit(self.{member(p.id)}.seat());" for p in own),
        *(() if own else ("            let _ = visit;",)),
        "        }",
        "    }",
        "};",
    ]
    return "\n".join(lines) + "\n"
