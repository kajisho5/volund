//! The example in examples/surface, outside of this repository: as a program, and as a page (docs/spec.md, chapter 26)

use crate::finish;
use crate::scene::Scene;
use std::path::Path;
use std::process::Command;

fn works(command: &mut Command) -> String {
    let done = finish(command);
    assert_eq!(done.code, Some(0), "{command:?}\n{}{}", done.out, done.err);
    done.out
}

/// A typeface with these letters. Each is a block, and the next one is higher
fn typeface(letters: &[char]) -> Vec<u8> {
    fn two(x: usize) -> [u8; 2] {
        (x as u16).to_be_bytes()
    }
    fn four(x: usize) -> [u8; 4] {
        (x as u32).to_be_bytes()
    }
    let count = letters.len() + 1; // number 0 is for those that are not there
    let shape = |i: usize| {
        let high = 200 + i * 120;
        let mut out = [1, 100, 0, 800, high, 3, 0].map(two).concat(); // one line around it, its edges, 4 points, no program
        out.extend([1; 4]); // each point is on the line
        out.extend([100, 700, 0, 65536 - 700, 0, 0, high, 0].map(two).concat());
        out
    };
    let mut head = vec![0; 54];
    head[18..20].copy_from_slice(&two(1000));
    head[50..52].copy_from_slice(&two(1)); // places take 4 bytes each
    let mut hhea = vec![0; 36];
    hhea[34..].copy_from_slice(&two(1));
    let mut sorted: Vec<(usize, usize)> = letters.iter().enumerate().map(|(i, &c)| (c as usize, i + 1)).collect();
    sorted.sort();
    let mut cmap = [0, 1, 3, 10, 0, 12, 12, 0].map(two).concat();
    [16 + sorted.len() * 12, 0, sorted.len()].iter().for_each(|&x| cmap.extend(four(x)));
    sorted.iter().for_each(|&(c, i)| cmap.extend([c, c, i].map(four).concat()));
    let size = shape(0).len();
    let tables: [(&[u8; 4], Vec<u8>); 6] = [
        (b"cmap", cmap),
        (b"glyf", (0..count).flat_map(shape).collect()),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", [two(1000), two(0)].concat()),
        (b"loca", (0..=count).flat_map(|i| four(i * size)).collect()),
    ];
    let mut out = [1, 0, tables.len(), 0, 0, 0].map(two).concat();
    let mut at = out.len() + tables.len() * 16;
    for (name, data) in &tables {
        out.extend([&name[..], &[0; 4], &four(at), &four(data.len())].concat());
        at += data.len();
    }
    tables.iter().for_each(|(_, data)| out.extend(data));
    out
}

/// Uses `sin`, `pow` and so on, with a surface next to it and without
const NUMBERS: &str = r#"
#[cfg(not(alone))]
fn surface() {
    use volund::{draw::*, surface::*};
    struct Dot;
    impl Piece for Dot {
        fn size(&self) -> (f32, f32) {
            (20.0, 20.0)
        }
        fn draw(&self, to: &mut Sheet) {
            to.dot(at(9.0, 9.0), 5.0, INK);
        }
    }
    assert!(Surface::new(Dot, LIGHT, 1.0).paint(&mut [0; 400]).is_some());
}
fn main() {
    #[cfg(not(alone))]
    surface();
    let start = std::env::args().count() as f64;
    let mut sum = 0_u64;
    for i in 0..200_000 {
        let x = start + f64::from(i) * 0.37;
        for y in [x.sin(), x.powf(1.37), (x * 0.001).exp(), x.ln(), (x as f32).tan().into()] {
            sum = (sum ^ y.to_bits()).wrapping_mul(0x100_0000_01b3);
        }
    }
    println!("{sum:016x}");
}
"#;

const STORY: &str = "\
0 the first picture: 200 x 48, painted 200 x 48 at 0, 0
1 pressed and dragged: 200 x 48, painted 176 x 48 at 0, 0
2 the window loses the focus: 200 x 48, painted 32 x 32 at 128, 16
3 a key it does not use: 200 x 48, nothing to paint
4 the dark colors: 200 x 48, painted 200 x 48 at 0, 0
5 at 200 %: 400 x 96, painted 400 x 96 at 0, 0
6 wider: 520 x 96, painted 520 x 96 at 0, 0
7 a name in Japanese: 520 x 96, painted ";

#[test]
fn a_program_and_a_page_show_the_same() {
    let (scene, here) = (Scene::new(), Path::new(env!("CARGO_MANIFEST_DIR")));
    let read = |name: &str| std::fs::read_to_string(here.join("examples/surface").join(name)).unwrap();
    let manifest = read("Cargo.toml");
    assert!(manifest.contains("path = \"../..\", default-features = false"));
    scene.put("Cargo.toml", manifest.replace("path = \"../..\"", &format!("path = '{}'", here.display())));
    for name in ["src/main.rs", "src/panel.rs", "src/web.rs"] {
        scene.put(name, read(name));
    }
    let letters: Vec<char> = "しきい値".chars().collect();
    scene.put("blocks.ttf", typeface(&letters));
    scene.put("src/bin/numbers.rs", NUMBERS);
    works(scene.command("cargo").env("RUSTFLAGS", "-Dwarnings --check-cfg=cfg(alone)").args(["build", "--release", "--offline"]));
    // the program keeps the math of its system
    let alone = scene.path("alone.exe");
    works(scene.command("rustc").args(["--edition", "2024", "-Copt-level=3", "--cfg", "alone", "src/bin/numbers.rs", "-o"]).arg(&alone));
    let numbers = scene.path("target/release").join(format!("numbers{}", std::env::consts::EXE_SUFFIX));
    assert_eq!(works(&mut scene.command(numbers)), works(&mut scene.command(alone)));

    let program = scene.path("target/release").join(format!("surface{}", std::env::consts::EXE_SUFFIX));

    let said = works(scene.command(&program).args(["pictures", "blocks.ttf"]));
    assert!(said.starts_with(STORY) && said.ends_with("しきい値, -17.0 dB\n"), "{said}");
    // the same again, in every pixel
    works(scene.command(&program).args(["again", "blocks.ttf"]));
    for n in 0..8 {
        let [one, two] = ["pictures", "again"].map(|folder| std::fs::read(scene.path(&format!("{folder}/{n}.pam"))).unwrap());
        assert!(one == two, "picture {n}");
    }
    // the letters are those of the typeface: the fourth block is higher than the first
    let picture = std::fs::read(scene.path("pictures/7.pam")).unwrap();
    let pixels = picture.split_at(picture.len() - 520 * 96 * 4).1.as_chunks::<4>().0;
    let dark = |x: usize| (0..56).filter(|y| pixels[y * 520 + x][0] < 128).count();
    let step = 28; // a letter of 1000 is as wide as the text is high: 14 pixels, at 200 %
    let blocks: Vec<usize> = (0..4).map(|i| dark(16 + step * i + step / 2)).collect();
    assert!(blocks.windows(2).all(|two| two[0] < two[1]), "{blocks:?}");

    // The page is the same file on every computer, so one of them is enough
    if cfg!(target_os = "linux") {
        works(scene.command("cargo").env("RUSTFLAGS", "-Dwarnings").args(["build", "--release", "--offline", "--lib", "--target", "wasm32-unknown-unknown"]));
        let page = here.join("tests/surface/page.mjs");
        let said = works(scene.command("node").arg(page).args(["target/wasm32-unknown-unknown/release/page.wasm", "pictures", "blocks.ttf"]));
        let same = |n: usize, bytes: usize| format!("{n}: painted {}, 0 of {bytes} differ, by 0 at most\n", u8::from(n != 3));
        let sizes = [38400, 38400, 38400, 38400, 38400, 153600, 199680, 199680];
        let want: String = sizes.iter().enumerate().map(|(n, &bytes)| same(n, bytes)).collect();
        assert_eq!(said, format!("not a typeface: 0\na typeface: 1\n{want}"));
    }
}
