//! # cad-core
//!
//! Framework-independent domain types shared by every other crate.
//!
//! Rules for this crate:
//! - No GPUI, no wgpu, no I/O, no threads. Everything here is plain data that a
//!   unit test can construct.
//! - The kernel (FreeCAD, see `cad-kernel`) is the source of truth for
//!   geometry and the parametric model. Types here mirror the *subset* the UI
//!   needs, in the shape the UI wants (feature list), not in
//!   FreeCAD's shape.
//! - Serde derives everywhere: the same structs are the JSON payloads of the
//!   kernel protocol (`cad-protocol`'s types use them, from here).

pub mod algo;
pub mod assembly;
pub mod display_states;
pub mod document;
pub mod exploded;
pub mod expr;
pub mod fit;
pub mod folders;
pub mod frame;
pub mod groups;
pub mod ids;
pub mod interface;
pub mod lines;
pub mod mass;
pub mod materials;
pub mod measure;
pub mod properties;
pub mod property;
pub mod ref_images;
pub mod rows;
pub mod section_views;
pub mod selection;
pub mod sheet_metal;
pub mod text_vars;
pub mod units;

pub use document::{
    Body, BodyKind, DocumentState, Feature, FeatureKind, ObjectStatus, ObjectSummary, Part,
    RefPlane, Variable,
};
pub use ids::{DocId, ElementKind, ElementName, ElementRef, ObjectName};
pub use property::{PropertyInfo, PropertyValue};
pub use selection::{Selection, SelectionFilter, SelectionItem};
pub use units::{Angle, Length, LengthUnit, MassUnit, Quantity, Units};
