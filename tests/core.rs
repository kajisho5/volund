//! A sound written in another language (docs/spec.md 6.9), with the real compilers. The header alone is in tool/tests/header.rs, and the calls alone in src/tests/foreign.rs

use crate::scene::{SPEC, Scene, between};
#[cfg(unix)]
use crate::{finish, scene::replaced, summary};
use crate::{only, text};

const LANGUAGES: [(&str, &str); 3] = [("c", "src/core.c"), ("cpp", "src/core.cpp"), ("zig", "src/core.zig")];

/// What `volund new --core` makes
#[test]
fn what_is_made() {
    let scene = Scene::new();
    for (name, file) in LANGUAGES {
        let slug = format!("in-{name}");
        let data = scene.json(&["new", &slug, "--core", name], 0);
        assert_eq!(text(data.at("files"), "source"), format!("{slug}/{file}"));
        let read = |file: &str| scene.text(&format!("{slug}/{file}"));
        assert_eq!(read("src/lib.rs").lines().last(), Some("volund::core!();"));
        assert!(read("volund.toml").contains("\n[build]\ncore = \"c\""));
        let guide = read("AGENTS.md");
        assert!(guide.contains(&format!("| `{file}` |")) && guide.contains("volund docs spec 6.9"));
        for only_rust in ["written in Rust", "`p.<id>`", "forbid(unsafe_code)", "setup.buffer"] {
            assert!(!guide.contains(only_rust), "{only_rust}");
        }
        for mark in ["{{", "}}|", "@FILE@"] {
            assert!([file, "build.rs", "src/lib.rs", "AGENTS.md"].iter().all(|file| !read(file).contains(mark)), "{mark}");
        }
        assert_eq!(scene.json(&["check", "-C", &slug], 0).at("problems").list(), []);
        // the same in Japanese
        let japanese = format!("{slug}-ja");
        scene.json(&["new", &japanese, "--core", name, "--lang", "ja"], 0);
        let guide = scene.text(&format!("{japanese}/AGENTS.md"));
        assert!(guide.contains("volund docs spec 6.9 --lang ja") && !guide.contains("音の処理は Rust") && !guide.contains("forbid(unsafe_code)"));
    }
    // the one in C is the example in the specification
    let example = between(between(SPEC, "### 6.9 ", "\n## 7. "), "```c\n", "```");
    let (_, made) = LANGUAGES.map(|(name, file)| (name, scene.text(&format!("in-{name}/{file}"))))[0].clone();
    assert_eq!(made.split_once("\n\n").unwrap().1, example);
}

/// The other kinds of template are for Rust only
#[test]
fn only_one_kind() {
    let scene = Scene::new();
    let data = scene.json(&["new", "in-c", "--core", "c", "--template", "eq"], 2);
    assert_eq!(text(only(&data), "title"), "with --core c, the only template is drive");
    assert!(!scene.path("in-c").exists());
    scene.json(&["new", "in-c", "--core", "c", "--template", "drive"], 0);
    scene.json(&["new", "in-rust", "--core", "rust", "--template", "eq"], 0);
    assert!(!scene.path("in-rust/build.rs").exists());
}

/// Records the sound of the product in Rust, and swaps in the other languages: S14 then says whether the sound is the same, down to the bit
#[cfg(unix)] // on Windows, build.rs uses zig, which the computers of the automatic tests do not have
#[test]
fn every_language_sounds_the_same() {
    let scene = Scene::new();
    let languages: &[_] = if finish(scene.command("sh").args(["-c", "command -v zig"])).code == Some(0) { &LANGUAGES } else { &LANGUAGES[..2] };
    scene.json(&["new", "blade"], 0);
    let run = |words: &[&str], code: i32| scene.json(&[words, &["-C", "blade"]].concat(), code);
    run(&["forge"], 0);
    run(&["temper", "--record"], 0);
    for (name, file) in languages {
        let _ = std::fs::remove_dir_all(scene.path("other"));
        scene.json(&["new", "other", "--core", name, "--id", "com.example.blade"], 0);
        for file in ["src/lib.rs", "build.rs", file] {
            scene.put(&format!("blade/{file}"), scene.text(&format!("other/{file}")));
        }
        scene.put("blade/volund.toml", replaced(&scene.text("other/volund.toml"), "\"Other\"", "\"Blade\""));
        run(&["forge"], 0);
        let number = |file: &str, start: &str| between(&scene.text(&format!("blade/build/{file}")), start, "\n").trim_end_matches(['U', 'L', ';']).to_string();
        assert_eq!(number("core.h", "#define VOLUND_HEADER "), number("volund.rs", "const HEADER: u64 = "));
        let data = run(&["temper", "--only", "S14,P04"], 0);
        assert_eq!(summary(&data), "2 checks: 2 passed, 0 failed, 0 skipped", "{name}\n{}", data.pretty());
        let report = scene.text("blade/build/temper/report.json");
        assert_eq!(report.matches("4 songs, bit-identical").count(), 2, "{name}\n{report}"); // CLAP and VST3
        // every other check too
        let data = run(&["temper", "--quick"], 0);
        assert_eq!(data.at("problems").list(), [], "{name}\n{}", data.pretty());
    }
}

/// The ready-made DSP parts, once in Rust and once in C. S14 plays 4 songs, and the parts move with the song. The other checks look at what C
/// could get wrong around a part: memory on the audio thread, what remains after reset(), the tail, the replay memory
#[cfg(unix)]
#[test]
fn the_parts_sound_the_same() {
    let scene = Scene::new();
    let run = |words: &[&str]| scene.json(&[words, &["-C", "blade"]].concat(), 0);
    scene.json(&["new", "blade"], 0);
    scene.put("blade/src/lib.rs", include_str!("core/parts.rs"));
    run(&["forge"]);
    run(&["temper", "--record"]);
    // VST3 tells the beat in another way than CLAP, with which the songs are recorded. So the last bits differ there, in Rust as well
    let songs = || {
        let data = run(&["temper", "--only", "S14"]);
        assert_eq!(summary(&data), "1 checks: 1 passed, 0 failed, 0 skipped", "{}", data.pretty());
        let report = scene.text("blade/build/temper/report.json");
        report.lines().filter(|line| line.contains("4 songs, ")).map(str::to_string).collect::<Vec<_>>()
    };
    let in_rust = songs();
    assert!(in_rust.len() == 2 && in_rust[0].contains("4 songs, bit-identical"), "{in_rust:?}");
    scene.json(&["new", "other", "--core", "c", "--id", "com.example.blade"], 0);
    for file in ["src/lib.rs", "build.rs"] {
        scene.put(&format!("blade/{file}"), scene.text(&format!("other/{file}")));
    }
    scene.put("blade/src/core.c", include_str!("core/parts.c"));
    scene.put("blade/volund.toml", replaced(&scene.text("other/volund.toml"), "\"Other\"", "\"Blade\""));
    run(&["forge"]);
    let data = run(&["temper", "--quick"]);
    assert_eq!(data.at("problems").list(), [], "{}", data.pretty());
    assert_eq!(songs(), in_rust);
    // the specification shows two functions of this core
    let shown = between(SPEC, "### 6.9 ", "\n## 7. ").split("```c\n").nth(2).unwrap().split("```").next().unwrap();
    assert_eq!(shown.split("\n\n").filter(|function| include_str!("core/parts.c").contains(function.trim())).count(), 2, "{shown}");
    // nobody outside sees the functions
    let made = std::fs::read_dir(scene.path("blade/build")).unwrap().map(|file| file.unwrap().path()).find(|path| path.extension().is_some_and(|x| x == "clap"));
    let binary = made.filter(|path| path.is_file()).map(|path| std::fs::read(path).unwrap()); // on macOS it is a folder
    assert!(binary.is_none_or(|data| !data.windows(17).any(|part| part == b"volund_ladder_run")));
}

/// A core in C that uses a button, a meter and numbers that are saved. P02 presses the button, saves, and opens the project in another instance
#[cfg(unix)]
#[test]
fn numbers_that_are_saved() {
    const CORE: &str = "#include \"../build/core.h\"
#include <stdlib.h>
struct core {
    float sum;
};
static core *create(void) { return calloc(1, sizeof(core)); }
static void destroy(core *it) { free(it); }
static void control(core *it, const core_params *p, const volund_context *cx) {
    float next[PROFILE_COUNT];
    if (p->profile.count != PROFILE_COUNT) abort();
    it->sum = 0.0f;
    for (int k = 0; k < PROFILE_COUNT; k++) {
        it->sum += p->profile.now[k] * (float)(k + 1);
        next[k] = p->profile.now[k] + 0.03125f;
    }
    if (volund_pressed(cx, BUTTON_LEARN)) volund_keep(cx, &p->profile, next);
    volund_show(cx, SHOW_HELD, p->profile.now[0]);
}
static void process(core *it, const core_params *p, const volund_block *b) {
    for (uint32_t c = 0; c < b->channels; c++)
        for (uint32_t i = 0; i < b->frames; i++) b->output[c][i] = b->input[c][i] * p->level.at[i] * it->sum;
}
const volund_core *volund_core_entry(void) {
    static const volund_core table = {.header = VOLUND_HEADER, .create = create, .destroy = destroy, .control = control, .process = process};
    return &table;
}
";
    const MORE: &str = "
[[param]]
id = \"level\"
name = \"Level\"
help = \"Volume\"
min = 0.0
max = 1.0
default = 1.0

[[saved]]
id = \"profile\"
count = 5
default = 0.0625

[[action]]
id = \"learn\"
name = \"Learn\"
help = \"Raises all of the numbers\"

[[readout]]
id = \"held\"
name = \"Held\"
";
    let scene = Scene::new();
    scene.json(&["new", "in-c", "--core", "c"], 0);
    let settings = scene.text("in-c/volund.toml");
    let (head, build) = (settings.split("[[param]]").next().unwrap(), &settings[settings.find("\n[build]").unwrap()..]);
    scene.put("in-c/volund.toml", format!("{head}{MORE}{build}"));
    scene.put("in-c/src/core.c", CORE);
    scene.json(&["forge", "-C", "in-c"], 0);
    let data = scene.json(&["temper", "--only", "S01,S05,P02,R01", "-C", "in-c"], 0);
    let skipped = usize::from(crate::temper::UNCOUNTED.contains(&"R01"));
    assert_eq!(summary(&data), format!("4 checks: {} passed, 0 failed, {skipped} skipped", 4 - skipped), "{}", data.pretty());
}

/// A core in C with an output for each drum, and one with a second side-chain. S24 switches them on and off
#[cfg(unix)]
#[test]
fn several_outputs_and_side_chains() {
    const DRUMS: &str = "#include \"../build/core.h\"
#include <stdlib.h>
struct core {
    float size[2];
};
static core *create(void) { return calloc(1, sizeof(core)); }
static void destroy(core *it) { free(it); }
static void reset(core *it) { it->size[0] = it->size[1] = 0.0f; }
static void note(core *it, const core_params *p, const volund_context *cx, const volund_note *n) {
    (void)p, (void)cx;
    if (n->on) it->size[n->key % 2] = n->force * 0.1f;
}
static void process(core *it, const core_params *p, const volund_block *b) {
    (void)p;
    for (uint32_t i = 0; i < b->frames; i++) {
        const float a = it->size[0] *= 0.999f, c = it->size[1] *= 0.998f;
        if (OUTPUT_LOW != 0 || (b->outputs[OUTPUT_LOW][0] != NULL && volund_output(b, OUTPUT_LOW, 0) == NULL)) abort();
        volund_add_to(b, OUTPUT_LOW, i, a, a);
        volund_add_to(b, OUTPUT_HIGH, i, c, -c);
    }
}
static double tail(const core *it, const core_params *p) { (void)it, (void)p; return 0.4; }
const volund_core *volund_core_entry(void) {
    static const volund_core table = {.header = VOLUND_HEADER, .create = create, .destroy = destroy, .reset = reset, .note = note, .process = process, .tail = tail};
    return &table;
}
";
    const KEYED: &str = "#include \"../build/core.h\"
#include <stdlib.h>
struct core {
    char nothing;
};
static core *create(void) { return calloc(1, sizeof(core)); }
static void destroy(core *it) { free(it); }
static void process(core *it, const core_params *p, const volund_block *b) {
    (void)it, (void)p;
    for (uint32_t c = 0; c < b->channels; c++) {
        const float *bass = volund_key(b, SIDECHAIN_BASS, c);
        for (uint32_t i = 0; i < b->frames; i++) b->output[c][i] = b->input[c][i] + (bass ? bass[i] : 0.0f);
    }
}
const volund_core *volund_core_entry(void) {
    static const volund_core table = {.header = VOLUND_HEADER, .create = create, .destroy = destroy, .process = process};
    return &table;
}
";
    let row = |kind: &str, id: &str| format!("\n[[{kind}]]\nid = \"{id}\"\nname = \"{id}\"\n");
    let drums = |head: &str| replaced(&replaced(head, "[\"distortion\"]", "[\"drum\"]"), "mix    = true\n", "") + &row("output", "low") + &row("output", "high");
    let keyed = |head: &str| head.to_string() + "\n[audio]\nsidechain = true\n" + &row("sidechain", "bass");
    let scene = Scene::new();
    for (name, core, settings) in [("drums", DRUMS, &drums as &dyn Fn(&str) -> String), ("keyed", KEYED, &keyed)] {
        scene.json(&["new", name, "--core", "c"], 0);
        let text = scene.text(&format!("{name}/volund.toml"));
        let (head, build) = (text.split("[[param]]").next().unwrap(), &text[text.find("\n[build]").unwrap()..]);
        scene.put(&format!("{name}/volund.toml"), settings(head) + build);
        scene.put(&format!("{name}/src/core.c"), core);
        scene.json(&["forge", "-C", name], 0);
        let data = scene.json(&["temper", "--only", "S01,S05,S12,S24,P01", "-C", name], 0);
        assert_eq!(summary(&data), "5 checks: 5 passed, 0 failed, 0 skipped", "{}", data.pretty());
    }
}

/// What the compiler of the other language says reaches the person, and so does a missing compiler
#[cfg(unix)]
#[test]
fn compile_errors() {
    let scene = Scene::new();
    scene.json(&["new", "in-c", "--core", "c"], 0);
    let source = scene.text("in-c/src/core.c");
    scene.put("in-c/src/core.c", replaced(&source, "p->tone.now", "p->tune.now"));
    let data = scene.json(&["forge", "--debug", "-C", "in-c"], 4);
    assert!(data.pretty().contains("tune") && data.pretty().contains("src/core.c"), "{}", data.pretty());
    scene.put("in-c/src/core.c", source);
    let said = finish(scene.volund(&["forge", "--debug", "-C", "in-c"]).env("CC", "no-such-compiler"));
    assert!(said.code == Some(4) && said.err.contains("no-such-compiler cannot be run"), "{}", said.err);
}

/// `volund::core!()` without `core = "c"`: the compiler says what to write
#[cfg(unix)]
#[test]
fn the_setting_is_missing() {
    let scene = Scene::new();
    scene.json(&["new", "in-c", "--core", "c"], 0);
    scene.put("in-c/volund.toml", replaced(&scene.text("in-c/volund.toml"), "core = \"c\"", "linker = \"volund\""));
    scene.put("in-c/build.rs", "fn main() {}\n");
    let data = scene.json(&["forge", "--debug", "-C", "in-c"], 4);
    assert!(data.pretty().contains("volund.toml does not say that the sound is in another language"), "{}", data.pretty());
    assert!(!scene.path("in-c/build/core.h").exists());
}
