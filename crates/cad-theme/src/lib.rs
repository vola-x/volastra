//! # cad-theme
//!
//! Colour is never hard-coded anywhere else in the codebase. A [`Theme`] is a
//! set of named tokens; the UI maps `ui.*` tokens onto widget styles and the
//! viewport maps `cad.*` tokens onto materials and overlay colours.
//!
//! Themes come from Base16 / Base24 schemes: programmer-editor
//! palettes such as Tokyo Night, Zenburn, Everforest and Monokai. `scheme`
//! parses the YAML subset those files use (no YAML dependency), `mapping`
//! derives tokens from the sixteen base colours, `builtin` bundles the schemes
//! in `themes/base16/`, `omarchy` reads the theme Omarchy shows. `data`
//! holds the colour maps for data (values on a surface, chart series),
//! which are not UI colours.

pub mod builtin;
pub mod color;
pub mod data;
pub mod mapping;
pub mod omarchy;
pub mod scheme;
pub mod tokens;

pub use color::Rgba;
pub use scheme::{Scheme, SchemeError, Variant};
pub use tokens::{CadTokens, EdgeTone, SketchColour, Theme, UiTokens};
