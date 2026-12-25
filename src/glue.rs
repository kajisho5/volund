//! `volund.toml` から作られるコードとマクロが使う入口。製品からは使わない

/// 検査のホスト（temper）も使う、CLAP と VST3 の決まり
pub mod abi {
    pub use crate::formats::clap::abi as clap;
    pub use crate::formats::vst3::abi as vst3;
    pub use crate::runtime::inspect::{INSPECTOR, Inspector, KINDS, Look, Place, Word};
}

pub use crate::formats::clap::abi::Entry as ClapEntry;
pub use crate::params::Seat;
pub use crate::view::button::Feel;
pub use crate::view::{beat, gauge, look};
use crate::Effect;
use crate::view::gauge::Gauge;
use crate::view::look::Look;
#[cfg(target_os = "macos")]
use crate::formats::au;
use crate::formats::{clap, vst3};
use std::ffi::{CStr, c_void};

/// CLAP の `clap_entry` の中身
pub const fn clap_entry<E: Effect>() -> ClapEntry {
    clap::Mouth::<E>::ENTRY
}

/// VST3 の `GetPluginFactory` が返すもの
pub fn vst3_factory<E: Effect>() -> *mut c_void {
    vst3::Mouth::<E>::factory()
}

/// AU の `volund_au_factory` が返すもの。名前は、Info.plist に書いてある
#[cfg(target_os = "macos")]
pub fn au_factory<E: Effect>() -> *mut c_void {
    au::factory::<E>()
}

/// つまみの曲線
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

/// つまみ 1 つの説明
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct ParamInfo {
    pub n: u32, // volund.lock の番号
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
    pub slot: Option<usize>, // 製品のつまみなら、何番目か。共通の枠のものは None
    pub look: Option<&'static Look>, // 窓での見た目。None なら標準
}

/// つまみのまとまり（8 個まで）
#[derive(Debug)]
#[allow(missing_docs)]
pub struct PageInfo {
    pub name: &'static str,
    pub params: &'static [u32],
}

/// 何を測るか。音は土台が測り、値は製品が `show()` で渡す
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum Reading {
    /// 製品に入る音
    Input,
    /// 最後に出る音
    Output,
    /// 入る音と、最後に出る音の両方。前と後を比べる
    Change,
    /// 音量を下げた分（dB）。目盛りは 0 から `max` まで
    Drop { slot: usize, max: f32 },
    /// 製品が決めた値
    Value { slot: usize, min: f32, max: f32 },
}

impl Reading {
    /// 製品が渡す値の、何番目か
    pub const fn slot(self) -> Option<usize> {
        match self {
            Reading::Drop { slot, .. } | Reading::Value { slot, .. } => Some(slot),
            Reading::Input | Reading::Output | Reading::Change => None,
        }
    }
}

/// 窓に出す、測った値 1 つ
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct ReadoutInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub reading: Reading,
    pub look: &'static Gauge,
}

/// 窓のボタン 1 つ
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct ActionInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    pub slot: usize, // 進み具合を渡す場所。製品が渡す値の、何番目か
    pub look: &'static beat::Look,
    pub feel: Feel,
}

/// 製品の説明。ホストへポインターで渡すものは、終わりに 0 の付いた文字にしておく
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
    pub actions: &'static [ActionInfo], // 32 個まで
    pub pages: &'static [PageInfo],
    pub auto_pages: bool, // [[page]] を書かずに、自動で 8 個ずつ分けた
    pub mono: bool,
    pub stereo: bool,
    pub sidechain: bool,
    pub notes: bool,       // 音符を受け取る（楽器か audio.midi_in）
    pub instrument: bool,  // 音の入力がない
    pub live_bypass: bool, // 録音スイッチが入っている間、Bypass にする（設計書の段階 4。まだ使っていない）
    pub replay: bool,      // 2 回目の再生は計算しない（audio.replay）
}

/// 生成コードが、古い `volund.toml` から作られたままでないかを確かめるための値（FNV-1a、64 ビット）
pub const fn fingerprint(data: &[u8]) -> u64 {
    let (mut x, mut i) = (0xCBF2_9CE4_8422_2325_u64, 0);
    while i < data.len() {
        x = (x ^ data[i] as u64).wrapping_mul(0x0000_0100_0000_01B3);
        i += 1;
    }
    x
}

/// `volund::params!()` が作る `Params` に付く
#[diagnostic::on_unimplemented(message = "`{Self}` は、つまみの入れ物ではない", label = "`type Params = Params;` と書く")]
pub trait Knobs: Send + Sized + 'static {
    /// 製品の説明
    const INFO: &'static PluginInfo;
    /// 作る
    fn new() -> Self;
    /// つまみを、`slot` の順に 1 つずつ見せる
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>));
}
