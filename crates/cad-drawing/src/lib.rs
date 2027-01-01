//! # cad-drawing
//!
//! Drawings of parts, without a window and without the engine:
//! the drawing's data ([`model`]), its styles and standards, `{{...}}`
//! variables ([`vars`]), and the layout that turns a drawing plus the
//! engine's projections and resolved references into one display list
//! ([`display`]) that the screen and every export draw from.
//!
//! The engine projects (`drawing.project`) and keeps references to model
//! geometry; everything shown is computed here, in Rust, with unit tests:
//! dimension values and anchors, view placement, hidden-line display,
//! section hatching, detail crops, the sheet format, text.

pub mod balloons;
pub mod bends;
pub mod bom;
pub mod dims;
pub mod display;
pub mod export;
pub mod fonts;
pub mod format;
pub mod geom;
pub mod hatch;
pub mod holes;
pub mod layout;
pub mod library;
pub mod merge;
pub mod model;
pub mod outline;
pub mod pick;
pub mod picture;
pub mod quick;
pub mod revisions;
pub mod sketch_geo;
pub mod sketches;
pub mod snap;
pub mod standard;
pub mod style;
pub mod symbols;
pub mod template;
pub mod tess;
pub mod text;
/// `{{...}}` in text: the one resolver, shared with a model's text
/// properties, so it lives in `cad-core`.
pub use cad_core::text_vars as vars;

pub use model::Drawing;

/// Why a rename was refused (a style, a folder, a sheet or a view); its
/// message is what the user reads.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RenameError {
    /// Nothing typed: what is renamed ("style", "folder") needs a name.
    #[error("{}", cad_words::drawing::lib::a_value_needs_a_name(.0))]
    Blank(&'static str),
    #[error("{}", cad_words::drawing::lib::there_is_already_a_kind_called(.kind, .name))]
    Taken { kind: &'static str, name: String },
    #[error("{}", cad_words::drawing::lib::no_kind_called_name(.kind, .name))]
    Missing { kind: &'static str, name: String },
    /// The row's item went meanwhile.
    #[error("{}", cad_words::drawing::lib::IT_IS_GONE)]
    Gone,
}

impl RenameError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Blank(what) => cad_words::drawing::lib::a_value_needs_a_name(what),
            Self::Taken { kind, name } => {
                cad_words::drawing::lib::there_is_already_a_kind_called(kind, name)
            }
            Self::Missing { kind, name } => {
                cad_words::drawing::lib::no_kind_called_name(kind, name)
            }
            Self::Gone => cad_words::drawing::lib::IT_IS_GONE.into(),
        }
    }
}
