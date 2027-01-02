//! volund assets (docs/spec.md 16.5): which files a saved sound needs. One that was moved, one with other contents and one that is gone are told apart

use crate::scene::Scene;
use crate::value::Value;
use crate::{errors, summary, text};
use std::fs;
use std::path::Path;

/// SHA-256 of "a recording"
const PRINT: &str = "973d5cd4d1c9a99d1e00481a952b1f3664919095bb4f153c489091d1123c9cde";

/// What a product saves (docs/spec.md, chapter 9): its id and version, no knobs, and the files
fn state(product: &str, files: &[(&str, &Path, u64, [u8; 32])]) -> Vec<u8> {
    let places = files.iter().flat_map(|(id, path, size, print)| [id.as_bytes(), &[0], path.to_str().unwrap().as_bytes(), &[0], &size.to_le_bytes(), print].concat());
    let chunks = [chunk(b"INFO", format!("{product}\x001.2.0\0").as_bytes()), chunk(b"PARM", &[0; 4]), chunk(b"FILE", &places.collect::<Vec<_>>())].concat();
    [&b"VOLUND\x01\0"[..], &(chunks.len() as u32).to_le_bytes(), &chunks].concat()
}
fn chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
    let head = [kind, &(body.len() as u32).to_le_bytes()].concat();
    let sum = !head.iter().chain(body).fold(!0_u32, |sum, byte| (0..8).fold(sum ^ u32::from(*byte), |sum, _| (sum >> 1) ^ (0xEDB8_8320 & (sum & 1).wrapping_neg())));
    [&head[..], &sum.to_le_bytes(), body].concat()
}
fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    data.chunks(3).flat_map(|three| {
        let all = (0..3).fold(0, |all, i| all << 8 | usize::from(three.get(i).copied().unwrap_or(0)));
        [18, 12, 6, 0].into_iter().enumerate().map(move |(i, by)| if i <= three.len() { char::from(LETTERS[all >> by & 63]) } else { '=' })
    }).collect()
}
fn print() -> [u8; 32] {
    std::array::from_fn(|i| u8::from_str_radix(&PRINT[2 * i..2 * i + 2], 16).unwrap())
}
fn files(data: &Value) -> &[Value] {
    data.at("products").list()[0].at("files").list()
}
fn states(data: &Value) -> Vec<&str> {
    files(data).iter().map(|one| text(one, "state")).collect()
}

/// The four cases of one file, from the day it was saved until it is gone
#[test]
fn one_file_that_goes_away() {
    let scene = Scene::new();
    let path = scene.put("mine/kick.wav", "a recording");
    scene.put("kick.vstpreset", [&b"VST3 something before it"[..], &state("com.example.pad", &[("sample", &path, 11, print())]), b"and after it"].concat());
    let ask = |words: &[&str], code| scene.json(&[&["assets", "kick.vstpreset"], words].concat(), code);

    let data = ask(&[], 0);
    assert_eq!(summary(&data), "1 product, 1 file: 0 missing or not the same");
    let product = &data.at("products").list()[0];
    assert_eq!((text(product, "id"), text(product, "version")), ("com.example.pad", "1.2.0"));
    let file = &files(&data)[0];
    let said = ["id", "file", "source", "state", "without", "sha256"].map(|key| text(file, key));
    assert_eq!(said, ["sample", "kick.wav", "external", "same", "silent", PRINT]);
    assert_eq!(file.at("size").whole(), Some(11));

    // other contents of the same length, and then of another one
    for other in ["A recording", "something else"] {
        scene.put("mine/kick.wav", other);
        let data = ask(&[], 1);
        assert_eq!((states(&data), errors(&data).len()), (vec!["changed"], 1));
    }

    // the right one is somewhere else, next to one that only has its name
    scene.put("other/kick.wav", "not it");
    scene.put("other/deep/renamed.wav", "a recording");
    let data = ask(&["--in", "other"], 0);
    assert_eq!((states(&data), text(&files(&data)[0], "now")), (vec!["moved"], "other/deep/renamed.wav"));
    assert_eq!(data.at("problems").list().len(), 1, "it has to be chosen again");

    fs::remove_file(&path).unwrap();
    assert_eq!(states(&ask(&[], 1)), ["missing"]);
    fs::remove_file(scene.path("other/deep/renamed.wav")).unwrap();
    let data = ask(&["--in", "other"], 1);
    assert_eq!(states(&data), ["missing"]);

    // It can be handed on: where it was on this computer is not in it, and nothing was copied
    let folder = scene.root.to_str().unwrap();
    for words in [&["assets", "kick.vstpreset", "--json"][..], &["assets", "kick.vstpreset"]] {
        let said = scene.run(words);
        assert!(!(said.out.clone() + &said.err).contains("mine") && !(said.out + &said.err).contains(folder));
    }
    assert_eq!(scene.files("."), ["kick.vstpreset", "other/kick.wav"]);
}

/// A project can hold several products, in Base64 with line breaks, and some of them twice
#[test]
fn everything_in_a_project() {
    let scene = Scene::new();
    let path = scene.put("a.wav", "a recording");
    let (pad, plain) = (state("com.example.pad", &[("sample", &path, 11, print()), ("other", &path, 0, [0; 32])]), state("com.example.plain", &[]));
    let broken = { let mut one = state("com.example.broken", &[]); *one.last_mut().unwrap() ^= 1; one };
    let folded = base64(&pad).as_bytes().chunks(76).map(|line| String::from_utf8_lossy(line).into_owned()).collect::<Vec<_>>().join("\n    ");
    let whole = format!("<data>\n    {folded}\n</data>\nstate = \"{}\"\nstate = \"{}\"\nstate = \"{}\" VOLUND Vk9MVU5E", base64(&plain), base64(&pad), base64(&broken));
    scene.put("song", whole);
    let data = scene.json(&["assets", "song"], 0);
    assert_eq!(data.at("products").list().iter().map(|one| text(one, "id")).collect::<Vec<_>>(), ["com.example.pad", "com.example.plain"]);
    // saved before it was read: nobody can know whether it is the one
    assert_eq!(states(&data), ["same", "unknown"]);
    assert_eq!(files(&data)[1].at("sha256"), &Value::Null);
    fs::remove_file(path).unwrap();
    assert_eq!(states(&scene.json(&["assets", "song"], 1)), ["missing"; 2]);

    scene.put("plain", &plain);
    assert_eq!(summary(&scene.json(&["assets", "plain"], 0)), "1 product: no files are needed");
    scene.put("broken", &broken);
    for (name, code) in [("broken", 1), ("nowhere", 2)] {
        assert_eq!(errors(&scene.json(&["assets", name], code)).len(), 1);
    }
    scene.json(&["assets", "plain", "--in", "nowhere"], 2);
}

/// Something else can be in the same Base64 before it, and other words right after it
#[test]
fn anywhere_in_base64() {
    let scene = Scene::new();
    for extra in 0..3 {
        // states of every length that matters to Base64
        let one = state(&format!("com.example.pad{}", &"xyz"[..extra]), &[]);
        for lead in 0..9 {
            for after in ["", "\nid=7", "\nx=1", " more words", "\"/>"] {
                let text = format!("<Chunk data\n{}{after}", base64(&[&b"12345678"[..lead], &one].concat()).trim_end_matches(if extra == 1 { '=' } else { '#' }));
                scene.put("song", &text);
                assert_eq!(scene.json(&["assets", "song"], 0).at("products").list().len(), 1, "{text}");
            }
        }
    }
}

/// The names in it come from whoever made it. In a terminal they are only names
#[test]
fn names_that_are_orders_for_a_terminal() {
    let scene = Scene::new();
    scene.put("one", state("com.example\x1b[2K", &[("a\rb", Path::new("/nowhere/kick\x1b[1A\n.wav"), 11, print())]));
    let said = scene.run(&["assets", "one"]);
    assert!((said.out.clone() + &said.err).chars().all(|c| c == '\n' || !c.is_control()), "{said:?}", said = said.out + &said.err);
    assert_eq!(text(&files(&scene.json(&["assets", "one"], 1))[0], "file"), "kick\x1b[1A\n.wav");
}

/// Not being allowed to read a file is not the same as finding other contents in it, and a name can be any bytes
#[cfg(unix)]
#[test]
fn files_that_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let scene = Scene::new();
    let path = scene.put("a.wav", "a recording");
    scene.put("one", state("com.example.pad", &[("sample", &path, 11, print())]));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&path).is_err() { // an administrator can read everything
        assert_eq!(states(&scene.json(&["assets", "one"], 1)), ["unreadable"]);
    }
}
#[cfg(target_os = "linux")]
#[test]
fn names_that_are_not_text() {
    use std::os::unix::ffi::OsStrExt;
    let scene = Scene::new();
    let odd = scene.root.join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    fs::create_dir(&odd).unwrap();
    fs::write(odd.join("b.wav"), "a recording").unwrap();
    fs::write(odd.join(std::ffi::OsStr::from_bytes(b"\xe9")), state("com.example.pad", &[("sample", Path::new("/nowhere/a.wav"), 11, print())])).unwrap();
    let mut command = scene.volund(&["assets", "--json", "--in"]);
    let said = crate::finish(command.arg(&odd).arg(odd.join(std::ffi::OsStr::from_bytes(b"\xe9"))));
    assert!(said.code == Some(0) && said.out.contains("moved"), "{}", said.out);
}

/// The place in it comes from whoever made it: a folder, a device or a place on another computer is not read
#[test]
fn places_that_are_not_files() {
    let scene = Scene::new();
    for place in [scene.root.to_str().unwrap(), "a.wav", "/dev/zero", r"\\elsewhere.invalid\share\a.wav", r"C:\nowhere\a.wav"] {
        scene.put("one", state("com.example.pad", &[("sample", Path::new(place), 11, print())]));
        assert_eq!(states(&scene.json(&["assets", "one"], 1)), ["missing"], "{place}");
    }
}
