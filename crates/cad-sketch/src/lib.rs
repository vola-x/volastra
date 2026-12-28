//! # cad-sketch
//!
//! Everything about editing a sketch that is neither drawing pixels nor
//! solving constraints. The UI feeds pointer/keyboard events into a
//! [`tools::SketchTool`], the tool asks the [`snap::Snapper`] where the cursor
//! really is, produces a preview and, on commit, a batch of
//! [`cad_protocol::sketch::SketchOp`]s plus inferred constraints from
//! [`autoconstrain`]. The app sends the batch to the kernel (`sketch.apply`)
//! and replaces the [`model::SketchModel`] with the returned state.
//!
//! The solver lives in the kernel (FreeCAD's planegcs). Interactive dragging
//! round-trips through `sketch.move_point`; if that is ever too slow, the plan
//! is to compile planegcs into the app for edit mode, behind the
//! same [`solver::SolverBackend`] trait.

pub mod autoconstrain;
pub mod bridge;
pub mod brought;
pub mod check;
pub mod clipboard;
pub mod control_points;
pub mod datum;
pub mod dimension;
pub mod dof;
pub mod drawn;
pub mod edit;
pub mod ellipse;
pub mod entry;
pub mod fit;
pub mod geometry;
pub mod glyphs;
pub mod held;
pub mod history;
pub mod items;
pub mod model;
pub mod offset;
pub mod ops;
pub mod regions;
pub mod relations;
pub mod select;
pub mod snap;
pub mod solver;
pub mod space;
pub mod space_transform;
pub mod space_trim;
pub mod spline;
pub mod template;
pub mod tools;
pub mod tracked;
pub mod underlay;

pub use cad_protocol::sketch::*;
pub use model::SketchModel;
