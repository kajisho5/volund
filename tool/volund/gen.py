"""volund.gen.hpp を作る。製品の C++ が最初に読むヘッダーで、形は include/volund/volund.hpp に合わせる"""

from __future__ import annotations

from .cpp import literal, member, step_name, type_name
from .lock import Lock
from .project import Param, Project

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


def clap_features(project: Project) -> list[str]:
    return list(dict.fromkeys(("audio-effect", *project.features, *sorted(project.layouts, reverse=True))))  # stereo が先


def vst3_features(project: Project) -> str:
    names = ["Fx", *(VST3_FEATURES[f] for f in project.features if f in VST3_FEATURES)]
    if len(project.layouts) == 1:  # 片方だけのとき、VST3 では分類にも書く
        names.append(project.layouts[0].capitalize())
    return "|".join(dict.fromkeys(names))


def _bool(value: bool) -> str:
    return "true" if value else "false"


def _text(value: str | None) -> str:
    return "nullptr" if value is None else literal(value)


def _param(p: Param, n: int, slot: int) -> str:
    if p.steps:
        numbers = f"0.0, {len(p.steps) - 1}.0, {p.default!r}, 1.0, 0.0f, Curve::Step"
        steps = f"steps_{n}, {len(p.steps)}"
    else:
        curve = {"symlog": "SymLog"}.get(p.curve, p.curve.capitalize())
        numbers = f"{p.min!r}, {p.max!r}, {p.default!r}, {p.k!r}, {p.smooth_ms!r}f, Curve::{curve}"
        steps = "nullptr, 0"
    names = ", ".join(map(literal, (p.id, p.name, p.help, p.unit)))
    labels = f"{_text(p.min_label)}, {_text(p.max_label)}"
    return f"    {{{n}, {names}, {numbers}, {_bool(p.automate)}, {_bool(p.restart)}, {labels}, {steps}, {slot}}},"


def header(project: Project, lock: Lock) -> str:
    own = [p for p in project.params if not p.frame]
    slots = {p.id: i for i, p in enumerate(own)}
    # ホストに見せる順番は番号の順。volund.toml を並べ替えても、ホストの中では動かない
    params = sorted(project.params, key=lambda p: lock.numbers[p.id])

    lines = ["// volund.toml と volund.lock から volund が作った。人は直さない", "#pragma once", "#include <volund/volund.hpp>", ""]
    for p in own:
        if p.steps:
            names = ", ".join(step_name(step, i) for i, step in enumerate(p.steps))
            lines += [f"enum class {type_name(p.id)} {{ {names} }};", ""]
    lines.append(f"struct Params : volund::detail::ParamSetOf<{len(own)}> {{")
    for p in own:
        kind = f"Choice<{type_name(p.id)}>" if p.steps else "Level" if p.unit == "dB" else "Range"
        lines.append(f"    volund::{kind} {member(p.id)}{{*this, {slots[p.id]}}};")
    lines += ["};", "", "namespace volund_gen {", "using namespace volund::detail;", f"inline constexpr char className[] = {literal(project.cls)};"]
    for p in params:
        if p.steps:
            lines.append(f"inline constexpr const char* steps_{lock.numbers[p.id]}[] = {{{', '.join(map(literal, p.steps))}}};")
    lines.append(f"inline constexpr const char* features[] = {{{', '.join(map(literal, clap_features(project)))}, nullptr}};")
    lines.append("inline constexpr ParamInfo params[] = {")
    lines += [_param(p, lock.numbers[p.id], slots.get(p.id, -1)) for p in params]
    lines.append("};")
    if project.pages:
        lines.append("inline constexpr PageInfo pages[] = {")
        lines += [f"    {{{literal(page.name)}, {{{', '.join(str(lock.numbers[i]) for i in page.params)}}}}}," for page in project.pages]
        lines.append("};")
    about = (project.id, project.name, project.version, project.summary, project.maker_name, project.maker_url)
    au = (lock.au_type, lock.au_subtype, project.maker_code, project.maker_name)
    vst3 = ", ".join(f"0x{byte:02x}" for byte in bytes.fromhex(lock.vst3))
    pages = f"pages, {len(project.pages)}" if project.pages else "nullptr, 0"
    flags = ("mono" in project.layouts, "stereo" in project.layouts, project.sidechain, project.live == "bypass", project.replay)
    lines += [
        "inline constexpr PluginInfo plugin{",
        f"    {', '.join(map(literal, about))},",
        f"    features, {literal(vst3_features(project))}, {', '.join(map(literal, au))},",
        f"    {{{vst3}}},",
        f"    params, {len(params)}, {pages}, {', '.join(map(_bool, flags))}}};",
        "}  // namespace volund_gen",
    ]
    return "\n".join(lines) + "\n"
