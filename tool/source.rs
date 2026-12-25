//! The VOLUND that a product uses. It is kept inside the tool, and forge writes it to build/volund/ of the product

macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_bytes!(concat!("../src/", $name)))),*] };
}

macro_rules! more {
    ($($file:ident)*) => { &[$((concat!("view/kit/more/", stringify!($file), ".rs"), include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/view/kit/more/", stringify!($file), ".rs")))),*] };
}
/// The parts of which there will be more. The list is read from the same file that the parts use
const MORE: &[(&str, &[u8])] = include!("../src/view/kit/more/list.rs");

/// The files of src/. src/tests/ is not used in a product
pub fn files() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    FILES.iter().chain(MORE).copied()
}
const FILES: &[(&str, &[u8])] = files![
    "dsp/filter.rs"
    "dsp/level.rs"
    "dsp/measure.rs"
    "dsp/mod.rs"
    "dsp/motion.rs"
    "dsp/over.rs"
    "dsp/room.rs"
    "dsp/shape.rs"
    "dsp/stereo.rs"
    "dsp/time.rs"
    "dsp/voice.rs"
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
    "runtime/atom.rs"
    "runtime/board.rs"
    "runtime/core.rs"
    "runtime/denormals.rs"
    "runtime/engine.rs"
    "runtime/frame.rs"
    "runtime/hint.rs"
    "runtime/inspect.rs"
    "runtime/instance.rs"
    "runtime/keys.rs"
    "runtime/knobs.rs"
    "runtime/mod.rs"
    "runtime/print.rs"
    "runtime/reels.rs"
    "runtime/replay.rs"
    "runtime/rest.rs"
    "runtime/room.rs"
    "runtime/samples.rs"
    "runtime/state.rs"
    "runtime/taste.rs"
    "runtime/text.rs"
    "runtime/thread.rs"
    "runtime/values.rs"
    "runtime/wire.rs"
    "view/beat.rs"
    "view/button.rs"
    "view/canvas.rs"
    "view/dial.rs"
    "view/font.rs"
    "view/gait.rs"
    "view/gauge.rs"
    "view/geist.bin"
    "view/hand.rs"
    "view/kit/change.rs"
    "view/kit/ear.rs"
    "view/kit/field.rs"
    "view/kit/fire.rs"
    "view/kit/form.rs"
    "view/kit/grain.rs"
    "view/kit/graph.rs"
    "view/kit/knob.rs"
    "view/kit/light.rs"
    "view/kit/list.rs"
    "view/kit/meter.rs"
    "view/kit/mod.rs"
    "view/kit/more/list.rs"
    "view/kit/more/mod.rs"
    "view/kit/nature.rs"
    "view/kit/own.rs"
    "view/kit/pick.rs"
    "view/kit/plot.rs"
    "view/kit/press.rs"
    "view/kit/show.rs"
    "view/kit/slide.rs"
    "view/kit/solid.rs"
    "view/kit/switch.rs"
    "view/kit/tell.rs"
    "view/kit/water.rs"
    "view/kit/write.rs"
    "view/latch.rs"
    "view/line.rs"
    "view/look.rs"
    "view/mod.rs"
    "view/motion.rs"
    "view/piece.rs"
    "view/plate.rs"
    "view/sheet.rs"
    "view/parts.rs"
    "view/screen.rs"
    "window/cocoa.rs"
    "window/mod.rs"
    "window/win32.rs"
    "window/x11.rs"
];

/// The Cargo.toml of VOLUND as the product sees it
pub fn manifest() -> String {
    format!(
        "# Made by volund forge. The contents are inside the volund command\n[package]\nname = \"volund\"\nversion = \"{}\"\nedition = \"2024\"\nrust-version = \"{}\"\n\n[lints.rust]\nunexpected_cfgs = {{ level = \"warn\", check-cfg = [\"cfg(volund_kit)\"] }}\n",
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_RUST_VERSION")
    )
}
