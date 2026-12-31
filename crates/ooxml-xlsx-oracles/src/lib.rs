//! ADR-0040: the Journal oracle tests of `ooxml-xlsx`, built as their own test binary.
//! The crate has no items outside `cfg(test)`; it reaches the library only through `test_support`.
#![cfg(test)]

pub use ooxml_xlsx::test_support::*;
pub use ooxml_xlsx::test_support::journal as lib_journal;

pub mod journal;
