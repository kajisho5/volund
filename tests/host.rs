//! The host in examples/host, which knows nothing of VOLUND, plays what volund repeat has kept

use crate::scene::Scene;
use crate::temper::sample;
use crate::{Said, finish, wav};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Compiled as its README says
static HOST: LazyLock<(Scene, PathBuf)> = LazyLock::new(|| {
    let scene = Scene::new();
    let (from, to) = (Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/host/main.rs"), scene.path("host.exe"));
    let done = finish(scene.command("rustc").args(["--edition", "2024", "-O", "-Dwarnings"]).arg(from).arg("-o").arg(&to));
    assert_eq!(done.code, Some(0), "{}", done.err);
    (scene, to)
});
fn host(plugin: &str, folder: &Path) -> Said {
    finish(HOST.0.command(&HOST.1).arg(plugin).arg(folder))
}
const SAME: &str = "as it was kept: same\nagain, in blocks of 1024: same\nsaved, loaded into a new one, with a pause, in blocks of 37 and 256: same\nmemory asked for while playing: 0 times\n";

/// A sound that goes through the product, and a folder to keep it in
fn sounds(scene: &Scene) {
    let sound = |step: f32| (0..9000).map(|i| (i as f32 * step).sin() * 0.3).collect::<Vec<f32>>();
    scene.put("in.wav", wav::bytes(44100, &[sound(0.05), sound(0.07)], 24));
    scene.put("key.wav", wav::bytes(44100, &[sound(0.01)], 16));
}

/// The product in `product` is built. Its settings are not the first ones, so that the state has to bring them back
pub fn plays(product: &Scene, plugin: &str, settings: &[&str]) {
    let scene = Scene::new();
    sounds(&scene);
    let [kept, input] = ["kept", "in.wav"].map(|name| scene.path(name).to_str().unwrap().to_string());
    product.json(&[&["repeat", &kept, "--record", "--input", &input], settings].concat(), 0);
    let said = host(product.path(plugin).to_str().unwrap(), &scene.path("kept"));
    assert!(said.code == Some(0) && said.out.ends_with(SAME), "{}{}", said.out, said.err);
}

/// An echo, a lookahead, a side-chain and knobs that move
#[test]
fn a_product_with_a_memory() {
    let product = sample("good");
    let plugin = "build/Temper Test.clap";
    plays(&product, plugin, &["--set", "drive=12"]);

    let scene = Scene::new();
    sounds(&scene);
    scene.put("events.toml", "tempo = 97.5\nfrom = 12345\nmeter = [3, 4]\nblocks = [64, 500, 1]\nmoves = [[3000, 4, 0.9], [7000, 4, 0.2], [7000, 6, 1]]\n");
    let plugin = product.path(plugin).to_str().unwrap().to_string();
    scene.json(&["repeat", "kept", "--record", "--input", "in.wav", "--side", "key.wav", "--events", "events.toml", "--plugin", &plugin], 0);
    let said = host(&plugin, &scene.path("kept"));
    assert!(said.code == Some(0) && said.out.ends_with(SAME), "{}{}", said.out, said.err);

    // It finds a difference, and says what it cannot play
    let whole = scene.text("kept/repeat.toml");
    scene.put("kept/repeat.toml", whole.replace("[7000, 4, 0.2]", "[7000, 4, 0.3]"));
    let said = host(&plugin, &scene.path("kept"));
    assert!(said.code == Some(1) && said.out.contains("as it was kept: differs from sample 7"), "{}{}", said.out, said.err);
    scene.put("kept/repeat.toml", whole.replace("com.example.temper", "com.example.other"));
    let said = host(&plugin, &scene.path("kept"));
    assert_eq!((said.code, said.err.trim()), (Some(2), "com.example.other is not in this file"));
}

/// An instrument has no input, and gets notes
pub fn plays_notes(product: &Scene, plugin: &str) {
    let scene = Scene::new();
    scene.put("events.toml", "blocks = [64, 500, 1]\nlength = 9000\nnotes = [[0, 60, 0.8], [1001, 64, 0.5], [5000, 60, 0], [8000, 64, 0]]\n");
    let [kept, events] = ["kept", "events.toml"].map(|name| scene.path(name).to_str().unwrap().to_string());
    product.json(&["repeat", &kept, "--record", "--events", &events], 0);
    let said = host(product.path(plugin).to_str().unwrap(), &scene.path("kept"));
    assert!(said.code == Some(0) && said.out.ends_with(SAME), "{}{}", said.out, said.err);
}
