//! 製品が使う VOLUND の中身。道具の中に入れておき、forge が製品の build/volund/ に書き出す

macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_bytes!(concat!("../src/", $name)))),*] };
}

/// src/ のファイル。src/tests/ は、製品では使わない
pub const FILES: &[(&str, &[u8])] = files![
    "effect.rs"
    "formats/au.rs"
    "formats/au/abi.rs"
    "formats/au/mac.rs"
    "formats/au/view.rs"
    "formats/clap.rs"
    "formats/clap/abi.rs"
    "formats/clap/gui.rs"
    "formats/mod.rs"
    "formats/vst3.rs"
    "formats/vst3/abi.rs"
    "formats/vst3/view.rs"
    "glue.rs"
    "lib.rs"
    "math/atan.rs"
    "math/exp.rs"
    "math/log.rs"
    "math/mod.rs"
    "math/names.rs"
    "math/other.rs"
    "math/pair.rs"
    "math/single.rs"
    "math/trig.rs"
    "memory.rs"
    "params.rs"
    "platform/linux.rs"
    "platform/windows.rs"
    "runtime/board.rs"
    "runtime/core.rs"
    "runtime/denormals.rs"
    "runtime/engine.rs"
    "runtime/frame.rs"
    "runtime/hint.rs"
    "runtime/inspect.rs"
    "runtime/instance.rs"
    "runtime/knobs.rs"
    "runtime/mod.rs"
    "runtime/print.rs"
    "runtime/reels.rs"
    "runtime/replay.rs"
    "runtime/room.rs"
    "runtime/samples.rs"
    "runtime/state.rs"
    "runtime/text.rs"
    "runtime/thread.rs"
    "runtime/values.rs"
    "view/canvas.rs"
    "view/font.rs"
    "view/geist.bin"
    "view/kit/ear.rs"
    "view/kit/knob.rs"
    "view/kit/list.rs"
    "view/kit/meter.rs"
    "view/kit/mod.rs"
    "view/kit/pick.rs"
    "view/kit/plot.rs"
    "view/kit/press.rs"
    "view/kit/slide.rs"
    "view/kit/switch.rs"
    "view/kit/tell.rs"
    "view/kit/write.rs"
    "view/line.rs"
    "view/mod.rs"
    "view/motion.rs"
    "view/piece.rs"
    "view/sheet.rs"
    "view/parts.rs"
    "view/screen.rs"
    "window/cocoa.rs"
    "window/mod.rs"
    "window/win32.rs"
    "window/x11.rs"
];

/// 製品から見た VOLUND の Cargo.toml
pub fn manifest() -> String {
    format!(
        "# volund forge が作った。中身は volund コマンドに入っている\n[package]\nname = \"volund\"\nversion = \"{}\"\nedition = \"2024\"\nrust-version = \"{}\"\n\n[lints.rust]\nunexpected_cfgs = {{ level = \"warn\", check-cfg = [\"cfg(volund_kit)\"] }}\n",
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_RUST_VERSION")
    )
}
