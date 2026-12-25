//! 増やしていく部品。1 つ 1 ファイルで、list.rs に名前を足すと、製品の `look`、部品の一覧、道具が製品に書き出すファイルの全部に入る（docs/window.md 3 章）

use super::Entry;
use crate::view::gauge::Gauge;

macro_rules! more {
    ($($file:ident)*) => {
        $(mod $file;)*
        /// 製品の窓で使うもの
        pub const GAUGES: &[&Gauge] = &[$(&$file::GAUGE),*];
        /// 作ったコード（build/volund.rs）が、1 つだけを名前で選ぶ所。一覧から選ぶと、全部が製品に入ってしまう
        pub mod one {
            $(pub use super::$file::GAUGE as $file;)*
        }
        /// 部品の一覧に並べるもの
        pub const ENTRIES: &[Entry] = &[$($file::ENTRY),*];
        /// ファイルの名前
        #[cfg(test)]
        pub(crate) const FILES: &[&str] = &[$(stringify!($file)),*];
    };
}
include!("list.rs");
