//! The way in for the code and macros made from `volund.toml`. Products do not use it

/// The definitions of CLAP and VST3, which the host for the checks (temper) uses too
pub mod abi {
    pub use crate::formats::clap::abi as clap;
    pub use crate::formats::vst3::abi as vst3;
    pub use crate::formats::{ASSETS, Assets, HISTORY, History};
    pub use crate::runtime::inspect::{INSPECTOR, Inspector, KINDS, Look, Place, Word};
}

/// A product whose sound is written in another language
pub mod foreign {
    pub use crate::foreign::{Foreign, Table, Wire, Wired, WiredKnob, WiredSaved};
}

pub use crate::formats::clap::abi::Entry as ClapEntry;
pub use crate::formats::{Member, Members};
pub use crate::params::{File, Held, Seat};
pub use crate::runtime::sounds::{self, SoundInfo};
pub use crate::runtime::state::{FORMAT as STATE_FORMAT, Needed, Needs, needs};
pub use crate::view::font::unexpected as unexpected_letter;
pub use crate::view::button::Feel;
pub use crate::view::parts::{SOUNDS_WIDTH, least, takes_width};
pub use crate::view::{Area, Point, at, beat, curve, file, gauge, look, sheet};
use crate::Effect;
use crate::view::gauge::Gauge;
use crate::view::look::Look;
use crate::view::own::Knob;
use crate::view::piece::Piece;
#[cfg(target_os = "macos")]
use crate::formats::au;
use crate::formats::{clap, vst3};
use std::ffi::{CStr, c_void};

/// For the parts of `volund::dsp` outside of a plug-in, as in `volund listen`
pub fn setup(rate: f64, channels: usize) -> crate::Setup {
    crate::Setup::new(rate, channels, true)
}

/// A product, for the list of what is in a file
pub const fn member<E: Effect>() -> Member {
    Member::of::<E>()
}

/// What is in `clap_entry` for CLAP
pub const fn clap_entry<M: Members>() -> ClapEntry {
    clap::Mouth::<M>::ENTRY
}

/// What `GetPluginFactory` returns for VST3
pub fn vst3_factory<M: Members>() -> *mut c_void {
    vst3::Mouth::<M>::factory()
}

/// What `volund_au_factory` returns for AU. The name is written in Info.plist. `which` is what macOS passes: the kind, the product and the maker it asks for
///
/// # Safety
/// `which` is null, or what macOS passed
#[cfg(target_os = "macos")]
pub unsafe fn au_factory<M: Members>(which: *const c_void) -> *mut c_void {
    // SAFETY: as the caller promised
    unsafe { au::factory(M::ALL, which.cast()) }
}

/// Runs the product as a program of its own, until the user ends it
#[cfg(any(test, volund_app))]
pub fn run<E: Effect>() -> std::process::ExitCode {
    crate::app::run(&member::<E>())
}

/// The curve of a knob
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Curve {
    Lin,
    Log,
    Skew,
    SymLog,
    Fader,
    Step,
}

/// The description of one knob
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct ParamInfo {
    pub n: u32, // the number in volund.lock
    pub id: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub k: f64,
    pub smooth_ms: f32,
    pub curve: Curve,
    pub automate: bool,
    pub restart: bool,
    pub min_label: Option<&'static str>,
    pub max_label: Option<&'static str>,
    pub steps: &'static [&'static str],
    pub slot: Option<usize>, // for a knob of the product, which one it is; None for those of the common frame
    pub look: Option<&'static Look>, // how it looks in the window; None for the standard one
}

/// A group of knobs (up to 8)
#[derive(Debug)]
#[allow(missing_docs)]
pub struct PageInfo {
    pub name: &'static str,
    pub params: &'static [u32],
}

/// What to measure. The core measures the audio; the product gives values with `show()`
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum Reading {
    /// The sound that goes into the product
    Input,
    /// The sound that comes out at the end
    Output,
    /// Both the sound that goes in and the one that comes out at the end. Compares before and after
    Change,
    /// By how much the volume was lowered (dB). The scale runs from 0 to `max`
    Drop { slot: usize, max: f32 },
    /// A value the product decides
    Value { slot: usize, min: f32, max: f32 },
}

impl Reading {
    /// Which of the values the product gives it is
    pub const fn slot(self) -> Option<usize> {
        match self {
            Reading::Drop { slot, .. } | Reading::Value { slot, .. } => Some(slot),
            Reading::Input | Reading::Output | Reading::Change => None,
        }
    }
}

/// One measured value shown in the window
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct ReadoutInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub reading: Reading,
    pub look: &'static Gauge,
}

/// One button in the window
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct ActionInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    pub slot: usize, // where its progress goes: which of the values the product gives
    pub look: &'static beat::Look,
    pub feel: Feel,
}

/// Numbers that are saved and are not a knob
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct SavedInfo {
    pub id: &'static str,
    pub count: usize,
    pub default: f32,
    pub preset: bool, // part of a sound with a name (docs/spec.md 10.1)
}

/// A file the user chooses in the window
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct FileInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub max_mb: u32,
}

/// An output or a side-chain besides the first one. Hosts know it by its place in the list
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct PortInfo {
    pub id: &'static str,
    pub name: &'static str,
}

/// The description of a product. What goes to the host as a pointer is text that ends in 0
#[derive(Debug)]
#[allow(missing_docs)]
pub struct PluginInfo {
    pub id: &'static CStr,
    pub name: &'static CStr,
    pub version: &'static CStr,
    pub summary: &'static CStr,
    pub vendor: &'static CStr,
    pub url: &'static CStr,
    pub features: &'static [&'static CStr],
    pub vst3_features: &'static str,
    pub au_type: &'static CStr,
    pub au_subtype: &'static CStr,
    pub au_maker: &'static CStr,
    pub vst3_id: [u8; 16],
    pub params: &'static [ParamInfo],
    pub readouts: &'static [ReadoutInfo],
    pub actions: &'static [ActionInfo], // up to 32
    pub saved: &'static [SavedInfo], // up to 8
    pub files: &'static [FileInfo],  // up to 8
    pub pages: &'static [PageInfo],
    pub auto_pages: bool, // split into groups of 8 by itself, because no [[page]] was written
    pub mono: bool,
    pub stereo: bool,
    pub sidechain: bool,
    pub sidechains: &'static [PortInfo], // after the first one. Up to 3, and only with `sidechain`
    pub outputs: &'static [PortInfo],    // after the main one. Up to 15, and only for an instrument
    pub notes: bool,       // takes notes (an instrument, or audio.midi_in)
    pub mpe: bool,         // each note has a pitch, a pressure and a slide of its own (audio.mpe)
    pub pedals: bool,      // the product takes care of the pedals itself (audio.pedals)
    pub sends: bool,       // sends notes (audio.midi_out)
    pub instrument: bool,  // has no audio input
    pub silent: bool,      // has no sound at all, only notes (note-effect)
    pub live_bypass: bool, // bypasses while the recording switch is on (stage 4 in the design document; not used yet)
    pub replay: bool,      // does not compute the second time through (audio.replay)
    pub ui: UiInfo,
    pub sounds: &'static [SoundInfo], // those that come with the product, in the order of the list
}

/// Whether this build has a window. False with `volund forge --no-window`: nothing that draws goes into the product then
pub const WINDOW: bool = !cfg!(volund_windowless);

/// How a knob looks, if there is a window
pub const fn knob(look: &'static Look) -> Option<&'static Look> {
    if WINDOW { Some(look) } else { None }
}
/// How a measured value looks. Without a window, one that draws nothing takes its place
pub const fn meter(look: &'static Gauge) -> &'static Gauge {
    if WINDOW { look } else { &gauge::NOTHING }
}
/// How a button looks. The same
pub const fn button(look: &'static beat::Look) -> &'static beat::Look {
    if WINDOW { look } else { &beat::NOTHING }
}

/// How the window opens (`[ui]`)
#[derive(Clone, Copy, Debug)]
pub struct UiInfo {
    pub size: Option<(u16, u16)>, // at 100 %. None for what the parts need
    pub zoom: (f32, f32),         // the lowest and highest scale. 1 is 100 %
    pub dark: Option<bool>,       // None follows the OS
    pub hidden: &'static [u32],   // knobs that are not in the window on purpose
    pub places: &'static [PlaceInfo], // `[[place]]`. If empty, the parts line up by themselves
}
impl UiInfo {
    /// Without `[ui]`
    pub const STANDARD: Self = UiInfo { size: None, zoom: (0.75, 3.0), dark: None, hidden: &[], places: &[] };
}

/// Where one part goes (`[[place]]`). In pixels at 100 %
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct PlaceInfo {
    pub what: What,
    pub at: (f32, f32), // the top left
    pub scale: f32,
    pub width: Option<f32>,  // before `scale`. None for what the part needs
    pub page: Option<usize>, // None for every page
}

/// What goes there
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub enum What {
    /// The number in volund.lock
    Param(u32),
    /// Which `[[readout]]`
    Readout(usize),
    /// Which `[[action]]`
    Action(usize),
    /// The name of the product
    Title,
    /// The name of the sound
    Sounds,
    /// The names of the pages
    Pages,
    /// A part from the code of the product
    Own(OwnInfo),
}

/// A part from the code of the product
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct OwnInfo {
    pub name: &'static str, // the path written in volund.toml. For a part of VOLUND, "volund." and its `look`: no path has a dot in it
    pub make: fn(&[Knob]) -> Box<dyn Piece>,
    pub params: &'static [u32], // the knobs it moves. Up to 16, and up to 24 for a curve of VOLUND itself
    pub readout: Option<usize>, // what it hears
}
impl OwnInfo {
    /// Whether it draws another picture at another sample rate, even if it hears nothing
    pub(crate) fn needs_rate(&self) -> bool {
        self.name == "volund.eq"
    }
    /// Whether keys are played in it. Then it shows the keys that are held, too
    pub(crate) fn plays(&self) -> bool {
        self.name == "volund.keyboard"
    }
    /// Whether the keys of the computer reach it although it moves no knob
    pub(crate) fn takes_keys(&self) -> bool {
        matches!(self.name, "volund.compare" | "volund.file")
    }
}

impl UiInfo {
    /// Whether one of the parts in the window does this
    pub(crate) fn has(&self, does: impl Fn(&OwnInfo) -> bool) -> bool {
        self.places.iter().any(|place| matches!(&place.what, What::Own(own) if does(own)))
    }
}

/// A value to see whether the generated code still comes from an old `volund.toml` (FNV-1a, 64 bits)
pub const fn fingerprint(data: &[u8]) -> u64 {
    let (mut x, mut i) = (0xCBF2_9CE4_8422_2325_u64, 0);
    while i < data.len() {
        x = (x ^ data[i] as u64).wrapping_mul(0x0000_0100_0000_01B3);
        i += 1;
    }
    x
}

/// Goes on the `Params` that `volund::params!()` makes
#[diagnostic::on_unimplemented(message = "`{Self}` is not the set of parameters", label = "write `type Params = Params;`")]
pub trait Knobs: Send + Sized + 'static {
    /// The description of the product
    const INFO: &'static PluginInfo;
    /// Makes one
    fn new() -> Self;
    /// Shows the knobs one by one, in the order of `slot`
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>));
    /// Shows the files of `[[file]]` one by one, in the order of `slot`
    fn files(&mut self, _visit: &mut dyn FnMut(&mut File)) {}
    /// Shows the numbers of `[[saved]]` one by one, in the order of `slot`
    fn saved(&mut self, _visit: &mut dyn FnMut(&mut Held)) {}
}

/// A picture of its own, for the charts of the volund command: rows of 0x00RRGGBB, `zoom` times as large as `width` and `height`
pub fn paint(width: f32, height: f32, zoom: f32, draw: impl FnOnce(&mut sheet::Sheet)) -> (usize, Vec<u32>) {
    let [across, down] = [width, height].map(|long| (long * zoom).ceil() as usize);
    let mut to = sheet::Sheet::new(&sheet::LIGHT, zoom);
    draw(&mut to);
    let mut canvas = crate::view::canvas::Canvas::new(across, down, sheet::LIGHT.ground);
    canvas.show(0, to.out);
    let mut pixels = vec![0; across * down];
    canvas.paint(|tile| {
        for y in 0..tile.height {
            let from = (tile.y + y) * across + tile.x;
            pixels[from..from + tile.width].copy_from_slice(&tile.pixels[y * crate::view::canvas::TILE..][..tile.width]);
        }
    });
    (across, pixels)
}
