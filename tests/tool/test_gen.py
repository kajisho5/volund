"""build/volund.rs（docs/spec.md 6.2 章）。本当にコンパイルする"""

import ast
import json
import os
import re
import subprocess
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor

from helper import EXAMPLE, ROOT, SAMPLE, Case, errors
from volund import gen, lock, project, rust

HEAD = EXAMPLE.split("[[param]]")[0]

# 逃がし方を間違えると、別の文字になるか、コンパイルできない文字
NASTY = ['引用 " と \\ と \\n', "三連 {} {0} }}", "なめらか 🗡 é", "%s %d {} // /* */", "'x' \\u{3042} \\x41 1", 'r#"(x)"#']

# つまみの表を、Python の書き方で出す
DUMP = r"""
use std::ffi::CStr;
use volund::glue::{Knobs, ParamInfo};
use volund::Steps;

volund::params!();

fn text(s: &str) -> String {
    format!("b'{}'", s.bytes().map(|b| format!("\\x{b:02x}")).collect::<String>())
}
fn c(s: &CStr) -> String {
    text(s.to_str().unwrap())
}
fn some(s: Option<&str>) -> String {
    s.map_or("None".into(), text)
}
fn flag(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}
fn param(p: &ParamInfo) {
    let texts = [p.id, p.name, p.help, p.unit].map(text).join(", ");
    let numbers = format!("{:?}, {:?}, {:?}, {:?}, {:?}, '{:?}'", p.min, p.max, p.default, p.k, p.smooth_ms, p.curve);
    let slot = p.slot.map_or("None".into(), |slot| slot.to_string());
    println!("({}, {texts}, {numbers}, {}, {}, {}, {}, {slot}),", p.n, flag(p.automate), flag(p.restart), some(p.min_label), some(p.max_label));
    println!("[{}],", p.steps.iter().map(|step| text(step) + ",").collect::<String>());
}
fn main() {
    let it = Params::INFO;
    println!("[({}),", [it.id, it.name, it.version, it.summary, it.vendor, it.url].map(c).join(", "));
    println!("({}, {}, {}, {}),", text(it.vst3_features), c(it.au_type), c(it.au_subtype), c(it.au_maker));
    println!("({}, {}, {}, {}, {}),", flag(it.mono), flag(it.stereo), flag(it.sidechain), flag(it.live_bypass), flag(it.replay));
    println!("{:?}, [{}],", it.vst3_id, it.features.iter().map(|feature| c(feature) + ",").collect::<String>());
    it.params.iter().for_each(param);
    for page in it.pages {
        println!("({}, {:?}),", text(page.name), page.params);
    }
    println!("]");
    check();
}
"""


def quote(value: object) -> str:
    return json.dumps(value, ensure_ascii=False)


class Code(Case):
    @classmethod
    def setUpClass(cls) -> None:
        """VOLUND は 1 度だけコンパイルして、使い回す"""
        cls.work = cls.enterClassContext(tempfile.TemporaryDirectory(prefix="volund "))

    def make(self, text: str) -> tuple[project.Project, lock.Lock]:
        product, report = self.load(text)
        self.assertIsNotNone(product, report.lines())
        made = lock.update(product, report)
        self.assertEqual(errors(report), [])
        (self.root / "build").mkdir(exist_ok=True)
        (self.root / "build" / "volund.rs").write_text(gen.code(product, made), encoding="utf-8", newline="\n")
        return product, made

    def cargo(self, word: str, source: str) -> str:
        """word（check か run）で動かす。警告も失敗とみなす"""
        (self.root / "src").mkdir(exist_ok=True)
        (self.root / "src" / "main.rs").write_text(source, encoding="utf-8")
        manifest = f'[package]\nname = "product"\nedition = "2024"\n[dependencies]\nvolund = {{ path = {quote(ROOT.as_posix())} }}\n[workspace]\n'
        (self.root / "Cargo.toml").write_text(manifest, encoding="utf-8")
        env = os.environ | {"CARGO_TERM_COLOR": "never", "CARGO_TARGET_DIR": self.work}
        done = subprocess.run(["cargo", word, "--quiet"], cwd=self.root, env=env, capture_output=True, encoding="utf-8", timeout=100)
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        return done.stdout

    def test_example_compiles(self) -> None:
        self.make(EXAMPLE)
        self.cargo("check", SAMPLE + "fn main() {}\n")

    def test_contents_arrive_unchanged(self) -> None:
        """volund.toml と volund.lock の中身が、src/glue.rs の決めた項目に、そのまま入る"""
        text = HEAD.replace("[frame]", "[frame]\nautogain = true\ndelta = true")
        text = text.replace("sidechain = false", 'sidechain = true\nlive = "bypass"\nreplay = false')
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
        steps = ["Soft Clip", "1/4", "-6 dB", "+6 dB", "C#", "なめらか", "★", "×2", "A-B", "é", "D・E", "x²", "E -6", *NASTY]
        text += f'[[param]]\nid = "filter.type"\nname = "型"\nhelp = "試し"\nsteps = {quote(steps)}\ndefault = "★"\n'
        product, made = self.make(text)

        def data(*values: object) -> tuple:
            return tuple(value.encode() if isinstance(value, str) else value for value in values)

        own = [p.id for p in product.params if not p.frame]
        expected = [
            data(product.id, product.name, product.version, product.summary, product.maker_name, product.maker_url),
            data(gen.vst3_features(product), made.au_type, made.au_subtype, product.maker_code),
            (True, True, True, True, False),
            list(bytes.fromhex(made.vst3)),
            list(data(*gen.clap_features(product))),
        ]
        for p in sorted(product.params, key=lambda p: made.numbers[p.id]):
            numbers = (0, len(p.steps) - 1, p.default, 1, 0) if p.steps else (p.min, p.max, p.default, p.k, p.smooth_ms)
            slot = own.index(p.id) if p.id in own else None
            texts = data(p.id, p.name, p.help, p.unit)
            curve = "Step" if p.steps else gen.CURVES[p.curve]
            expected.append((made.numbers[p.id], *texts, *numbers, curve, p.automate, p.restart, *data(p.min_label, p.max_label), slot))
            expected.append(list(data(*p.steps)))
        expected += [(page.name.encode(), [made.numbers[i] for i in page.params]) for page in product.pages]

        names = "SoftClip _1_4 Minus6DB Plus6DB CSharp なめらか Step6 _2 AB É DE X EMinus6".split()
        checks = "".join(f"    assert!(FilterType::{name}.index() == {i} && FilterType::from_index({i}) == FilterType::{name});\n" for i, name in enumerate(names))
        out = self.cargo("run", f"{DUMP}fn check() {{\n{checks}}}\n")
        self.assertEqual(ast.literal_eval(out), expected)

    def test_no_params_and_many(self) -> None:
        nothing = re.sub(r"\[frame\][^\[]*", "", HEAD)  # Bypass だけで、ページもない
        many = "".join(f'[[param]]\nid = "p{i}"\nname = "P{i}"\nhelp = "試し"\nmin = 0\nmax = 1\ndefault = 0\n' for i in range(1024))
        for text in (nothing, HEAD, HEAD + many):
            with self.subTest(params=text.count("[[param]]"), frame="[frame]" in text):
                self.make(text)
                self.cargo("check", "volund::params!();\nfn main() {\n    let _ = <Params as volund::glue::Knobs>::new();\n}\n")

    def test_numbers_follow_the_lock(self) -> None:
        """並べ替えても、ホストに見せる順番は番号の順。slot は volund.toml の順"""
        self.make(EXAMPLE)
        drive, rest = EXAMPLE[EXAMPLE.index("[[param]]") :].split("\n\n", 1)
        self.make(HEAD + rest.replace("[[page]]", drive + "\n[[page]]"))
        rows = re.findall(r'ParamInfo \{ n: (\d+), id: "([^"]+)", .* slot: (?:Some\()?(\w+)', (self.root / "build" / "volund.rs").read_text(encoding="utf-8"))
        expected = "1 volund.bypass None, 2 volund.mix None, 3 volund.output None, 4 drive 2, 5 tone 0, 6 shape 1"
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
    def compiles(self, source: str) -> bool:
        with tempfile.TemporaryDirectory() as folder:  # 出力先を /dev/null にすると、root で動かしたときに /dev/null を置き換えてしまう
            command = ["rustc", "--edition", "2024", "--crate-type", "lib", "--emit", "metadata", "-"]
            return subprocess.run(command, input=source, capture_output=True, encoding="utf-8", cwd=folder).returncode == 0

    def test_keywords_match_the_compiler(self) -> None:
        """使えないと決めた名前は、本当に使えない。使えると決めた名前は使える"""
        free = {"auto", "default", "float", "raw", "register", "safe", "union"}
        words = sorted(rust.KEYWORDS | free)
        with ThreadPoolExecutor(4) as pool:
            fine = pool.map(self.compiles, (f"pub struct P {{ pub {word}: u8 }}" for word in words))
        self.assertEqual({word for word, ok in zip(words, fine, strict=True) if ok}, free)

    def test_names_of_the_prelude(self) -> None:
        """段階の型に付けると困る名前が、断る一覧に全部ある。下の 4 つは、製品のコードにはまず出てこないので許す"""
        prelude = (ROOT / "src" / "lib.rs").read_text(encoding="utf-8").split("pub mod prelude {")[1]
        self.assertEqual(set(re.findall(r"\b[A-Z][a-z]\w*", prelude)) - set(rust.TAKEN), {"Range", "Level", "Choice", "Transport"})


if __name__ == "__main__":
    unittest.main()
