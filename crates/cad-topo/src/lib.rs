//! # cad-topo
//!
//! Topological naming for the app's engine, redesigned rather than ported: FreeCAD names
//! an element by a text describing its history and finds it again by that
//! text, then by geometry, then loses it; it re-points references silently
//! and its names hold report positions and random numbers. Here:
//!
//! - **Ids** ([`ElementId`]): every face, edge and vertex of a result has a
//!   fixed 128-bit id (xxh3-128) from the feature, the role, its sorted
//!   sources and order-free discriminators. Shared or modified one to one,
//!   an element keeps its id; split, each piece gets one from its parent
//!   and what bounds it; merged, one from its sorted sources; generated,
//!   one from the feature, the role and its sorted sources; with no
//!   history, one from the feature and its sorted neighbours. Never OCCT's
//!   report order, a rank or a random number: twins are told apart by
//!   their neighbours and the side of their source faces, and what
//!   geometry alone tells apart is kept marked ambiguous.
//! - **Named shapes** ([`NamedShape`]): a shape, its elements' ids and who
//!   made each, and its derivation table ([`Derivation`]): how each came to
//!   be, and the ancestors of what was split or merged.
//! - **The operation wrapper** ([`name`]): every operation's result is
//!   named by one function from its inputs' ids and OCCT's history, a pure
//!   function, so the same rebuild gives the same ids on any number of
//!   threads; roots are sketch curves ([`name_sketch`]) and imported shapes
//!   ([`NamedShape::roots`]). No process-wide registry.
//! - **References** ([`Reference`]): an element's id and a geometric
//!   [`Signature`] and its lineage (what it was split or merged from),
//!   resolved ([`resolve`], [`resolve_all`]) to a [`Verdict`]: kept,
//!   followed into its pieces or what it merged into (or back into what it
//!   came from), found by geometry (one element where it was, with a
//!   margin), found between what it ran between ([`Beside`]), ambiguous,
//!   lost, or changed. Never a guess. Many at once in one pass, against an index of
//!   the shape's elements by carrier and box.
//! - **Origins** ([`Origins`]): which feature made an element, through the
//!   features that copied it.
//!
//! ## Licence
//!
//! LGPL-2.1-or-later. Copyright (C) 2026 The Volastra authors.
//!
//! Parts are ported from FreeCAD (its `src/Mod/Part/App`) and changed since. FreeCAD's code in them is
//! copyright (c) Juergen Riegel, Werner Mayer, Victor Titov (DeepSOIC), Nathan Miller,
//! Jan Rheinländer, Zheng Lei (realthunder), Uwe Stöhr, Eivind Kvedalen, the FreeCAD
//! Project Association and FreeCAD's other authors.

mod beside;
mod described;
mod id;
mod matcher;
mod moved;
mod named;
mod origin;
mod reference;
mod turns;
mod twins;

pub use beside::{Beside, Near};
pub use cad_occt::Kind;
pub use described::Described;
pub use id::{ElementId, IdHasher};
pub use moved::moved;
pub use named::{
    Derivation, Element, NamedShape, NamingError, Role, name, name_curves, name_sketch,
};
pub use origin::{Origin, Origins};
pub use reference::{
    Carrier, Reference, Signature, Verdict, lineage, pieces_of, resolve, resolve_all,
    resolve_by_id, resolve_id, signature,
};
