//! `make words-check`: every crate compiled with a [`Text`],
//! a [`Msg`] or a [`Shown`] passed by reference as a message's argument refused. Passed by
//! reference, one is drawn once, in the language showing, and never again;
//! passed by value it nests and follows the language. Stable Rust cannot leave
//! them out of a blanket impl, so this needs an auto trait: the target sets
//! `CAD_WORDS_CHECK`, for which `build.rs` sets the `words_check` cfg, and
//! `RUSTC_BOOTSTRAP=1`, with which a stable compiler accepts nightly features.
//! A normal build never reads this file.
//!
//! An auto trait is left out of every type with one of those in it: an error
//! with a Text in it is refused too (pass its `text()`), and so is one with a
//! trait object in it, which an auto trait cannot see into
//! (`std::io::Error` is let in by name; another is passed as `&e.to_string()`,
//! its own words, which are not in the catalogue).

use crate::{Msg, Shown, Text};

/// What an argument passed by reference may be: see the module.
pub auto trait NotWords {}
impl !NotWords for Text {}
impl !NotWords for Msg {}
impl !NotWords for Shown {}
impl NotWords for std::io::Error {}
