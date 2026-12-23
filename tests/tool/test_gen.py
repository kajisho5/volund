"""volund.gen.hpp（docs/spec.md 6.2 章）。g++ と clang++ のある分だけ、本当にコンパイルする"""

import ast
import json
import re
import shutil
import subprocess
import unittest

from helper import EXAMPLE, ROOT, SAMPLE, Case, errors
from volund import cpp, gen, lock, project

COMPILERS = [name for name in ("g++", "clang++") if shutil.which(name)]
FLAGS = "-std=c++17 -Wall -Wextra -Wpedantic -Wshadow -Wconversion -Wno-sign-conversion -Werror".split()
HEAD = EXAMPLE.split("[[param]]")[0]

# 逃がし方を間違えると、別の文字になるか、コンパイルできない文字
NASTY = ['引用 " と \\ と \\n', "三連 ??= ??/ ??( ?", "なめらか 🗡 é", "%s %d {} // /* */", "'x' \\u3042 \\x41 1", "R\"(x)\""]


# ヘッダーの中身を、項目の名前で読んで、Python の書き方で出す
DUMP = r"""#include "volund.gen.hpp"
#include <cstdio>
void put(const char* s) {
    std::printf(s == nullptr ? "None" : "b'");
    for (const char* c = s; c != nullptr && *c != 0; ++c) std::printf("\\x%02x", static_cast<unsigned>(*c) & 0xffu);
    std::printf(s == nullptr ? ", " : "', ");
}
void put(double v) { std::printf("%.17g, ", v); }
void put(int v) { std::printf("%d, ", v); }
void put(unsigned v) { std::printf("%u, ", v); }
void put(bool v) { std::printf(v ? "True, " : "False, "); }
template <class T> void put(const T* list, int count) { for (int i = 0; i < count; ++i) put(list[i]); }
template <class... T> void row(T... values) { std::printf("("); (put(values), ...); std::printf("), "); }
int main() {
    const auto& it = volund_gen::plugin;
    std::printf("[");
    row(it.id, it.name, it.version, it.summary, it.vendor, it.url);
    row(it.vst3Features, it.auType, it.auSubtype, it.auMaker, it.auMakerName);
    row(it.mono, it.stereo, it.sidechain, it.liveBypass);
    std::printf("(");
    for (unsigned byte : it.vst3Id) put(byte);
    std::printf("), (");
    for (auto feature = it.features; *feature != nullptr; ++feature) put(*feature);
    std::printf("), ");
    for (int i = 0; i < it.paramCount; ++i) {
        const auto& p = it.params[i];
        row(p.n, p.id, p.name, p.help, p.unit, p.min, p.max, p.def, p.k, double{p.smoothMs}, static_cast<int>(p.curve), p.automate, p.restart,
            p.minLabel, p.maxLabel, p.slot);
        std::printf("(");
        put(p.steps, p.stepCount);
        std::printf("), ");
    }
    for (int i = 0; i < it.pageCount; ++i) {
        std::printf("(");
        put(it.pages[i].name);
        put(it.pages[i].n, 8);
        std::printf("), ");
    }
    std::printf("]");
}
"""


def quote(value: object) -> str:
    return json.dumps(value, ensure_ascii=False)


class Header(Case):
    def make(self, text: str) -> tuple[project.Project, lock.Lock]:
        product, report = self.load(text)
        self.assertIsNotNone(product, report.lines())
        made = lock.update(product, report)
        self.assertEqual(errors(report), [])
        (self.root / "volund.gen.hpp").write_text(gen.header(product, made), encoding="utf-8", newline="\n")
        return product, made

    def compile(self, compiler: str, source: str, *more: str) -> None:
        (self.root / "main.cpp").write_text(source, encoding="utf-8")
        command = [compiler, *FLAGS, f"-I{ROOT / 'include'}", f"-I{self.root}", str(self.root / "main.cpp"), *more]
        done = subprocess.run(command, capture_output=True, encoding="utf-8", timeout=100)
        self.assertEqual((done.returncode, done.stderr), (0, ""))

    def test_example_compiles(self) -> None:
        self.make(EXAMPLE)
        for compiler in COMPILERS:
            with self.subTest(compiler):
                self.compile(compiler, SAMPLE, "-fsyntax-only")

    def test_contents_arrive_unchanged(self) -> None:
        """volund.toml と volund.lock の中身が、volund.hpp の決めた項目に、そのまま入る"""
        text = HEAD.replace("[frame]", "[frame]\nautogain = true\ndelta = true").replace("sidechain = false", 'sidechain = true\nlive = "bypass"')
        text = text.replace('"入力を持ち上げて歪ませ、高い音を丸める"', quote(" ".join(NASTY)))
        shapes = (
            ("lin", "-1e-7", "3.4e38", "automate = false"),
            ("log", 20, 20000, 'unit = "Hz"\nsmooth_ms = 0.5'),
            ("skew", 0, 1, "k = 0.3\nrestart = true"),
            ("symlog", -8, 8, ""),
            ("fader", -100, 10, 'unit = "dB"'),
        )
        for (curve, low, high, more), name in zip(shapes, NASTY, strict=False):
            text += f'[[param]]\nid = "{curve}.b_c"\nname = {quote(name)}\nhelp = """\n1 行目\n{quote(name)[1:-1]}"""\n'
            text += f'min = {low}\nmax = {high}\ndefault = {high}\ncurve = "{curve}"\nmax_label = {quote(name)}\n{more}\n'
        steps = ["Soft Clip", "1/4", "-6 dB", "+6 dB", "C#", "なめらか", "★", "×2", "Ａ", "A-B", "é", "C・D", "x²", "E -6", *NASTY]
        text += f'[[param]]\nid = "filter.type"\nname = "型"\nhelp = "試し"\nsteps = {quote(steps)}\ndefault = "★"\n'
        product, made = self.make(text)

        curves = ("lin", "log", "skew", "symlog", "fader", "step")  # volund.hpp の Curve の順
        own = [p.id for p in product.params if not p.frame]
        expected = [
            (product.id, product.name, product.version, product.summary, product.maker_name, product.maker_url),
            (gen.vst3_features(product), made.au_type, made.au_subtype, product.maker_code, product.maker_name),
            (True, True, True, True),
            tuple(bytes.fromhex(made.vst3)),
            tuple(gen.clap_features(product)),
        ]
        for p in sorted(product.params, key=lambda p: made.numbers[p.id]):
            numbers = (0, len(p.steps) - 1, p.default, 1, 0, 5) if p.steps else (p.min, p.max, p.default, p.k, p.smooth_ms, curves.index(p.curve))
            slot = own.index(p.id) if p.id in own else -1
            expected.append((made.numbers[p.id], p.id, p.name, p.help, p.unit, *numbers, p.automate, p.restart, p.min_label, p.max_label, slot))
            expected.append(p.steps)
        for page in product.pages:
            expected.append((page.name, *(made.numbers[i] for i in page.params), *[0] * (8 - len(page.params))))

        names = "Soft_Clip _1_4 Minus6_dB Plus6_dB CSharp なめらか Step6 _2 Ａ A_B é C_D x E_Minus6".split()
        checks = "".join(f"static_assert(static_cast<int>(FilterType::{name}) == {i});\n" for i, name in enumerate(names))
        for compiler in COMPILERS:
            with self.subTest(compiler):
                self.compile(compiler, DUMP + checks, "-o", str(self.root / "main"))
                out = subprocess.run([str(self.root / "main")], capture_output=True, encoding="ascii", check=True).stdout
                found = [tuple(v.decode() if isinstance(v, bytes) else v for v in row) for row in ast.literal_eval(out)]
                self.assertEqual(found, expected)

    def test_no_params_and_many(self) -> None:
        nothing = re.sub(r"\[frame\][^\[]*", "", HEAD)  # Bypass だけで、ページもない
        many = "".join(f'[[param]]\nid = "p{i}"\nname = "P{i}"\nhelp = "試し"\nmin = 0\nmax = 1\ndefault = 0\n' for i in range(1024))
        for text in (nothing, HEAD, HEAD + many):
            self.make(text)
            for compiler in COMPILERS:
                with self.subTest(compiler, params=text.count("[[param]]"), frame="[frame]" in text):
                    self.compile(compiler, '#include "volund.gen.hpp"\nint main() { Params p; static_cast<void>(p); }\n', "-fsyntax-only")

    def test_numbers_follow_the_lock(self) -> None:
        """並べ替えても、ホストに見せる順番は番号の順。slot は volund.toml の順"""
        self.make(EXAMPLE)
        drive, rest = EXAMPLE[EXAMPLE.index("[[param]]") :].split("\n\n", 1)
        self.make(HEAD + rest.replace("[[page]]", drive + "\n[[page]]"))
        rows = re.findall(r'^    \{(\d+), "([^"]+)".*, (-?\d+)\},$', (self.root / "volund.gen.hpp").read_text(encoding="utf-8"), re.M)
        expected = "1 volund.bypass -1, 2 volund.mix -1, 3 volund.output -1, 4 drive 2, 5 tone 0, 6 shape 1"
        self.assertEqual(", ".join(map(" ".join, rows)), expected)

    def test_features(self) -> None:
        both = "layouts   = " + '["mono", "stereo"]'
        for features, layouts, vst3, clap in (
            ('["distortion"]', '["mono", "stereo"]', "Fx|Distortion", "audio-effect distortion stereo mono"),
            ('["compressor", "limiter", "mastering"]', '["mono"]', "Fx|Dynamics|Mastering|Mono", "audio-effect compressor limiter mastering mono"),
            ('["granular", "example-audio:odd"]', '["stereo"]', "Fx|Stereo", "audio-effect granular example-audio:odd stereo"),
            ('["stereo", "reverb"]', '["stereo", "mono"]', "Fx|Reverb", "audio-effect stereo reverb mono"),
        ):
            product, _ = self.make(EXAMPLE.replace('["distortion"]', features).replace(both, "layouts = " + layouts))
            self.assertEqual((gen.vst3_features(product), " ".join(gen.clap_features(product))), (vst3, clap))
        self.assertLess(len("|".join(["Fx", *dict.fromkeys(gen.VST3_FEATURES.values()), "Stereo"])), 128)  # VST3 の入れ物の大きさ
        self.assertLessEqual(set(gen.VST3_FEATURES), set(project.FEATURES))


class Names(unittest.TestCase):
    def test_keywords_match_the_compiler(self) -> None:
        """使えないと決めた名前と、使えると決めた名前が、コンパイラと合うか"""
        for compiler in COMPILERS:
            for word in sorted(cpp.KEYWORDS):
                source = f"int {word} = 1; int main() {{ return {word}; }}"
                standard = "-std=c++20"  # C++17 では使えても、先のバージョンで使えなくなる言葉も断る
                done = subprocess.run([compiler, standard, "-w", "-xc++", "-fsyntax-only", "-"], input=source, capture_output=True, encoding="utf-8")
                self.assertNotEqual(done.returncode, 0, f"{compiler}: {word}")


if __name__ == "__main__":
    unittest.main()
