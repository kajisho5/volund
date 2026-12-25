//! Parts that keep being added, one file each. A name in list.rs puts it in a product's `look`, the list of parts, and the files the tool writes into products (docs/window.md, chapter 3)

use super::Entry;
use crate::view::gauge::Gauge;

macro_rules! more {
    ($($file:ident)*) => {
        $(mod $file;)*
        /// For use in product windows
        pub const GAUGES: &[&Gauge] = &[$(&$file::GAUGE),*];
        /// Where the generated code (build/volund.rs) picks just one by name. Picking from the list would put all of them into the product
        pub mod one {
            $(pub use super::$file::GAUGE as $file;)*
        }
        /// What goes on the list of parts
        pub const ENTRIES: &[Entry] = &[$($file::ENTRY),*];
        /// Names of the files
        #[cfg(test)]
        pub(crate) const FILES: &[&str] = &[$(stringify!($file)),*];
    };
}
include!("list.rs");
