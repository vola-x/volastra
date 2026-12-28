//! # velarium
//!
//! Velarium, the app's surface solver: one smooth NURBS
//! surface stretched across a boundary, meeting the faces beside it in
//! position (G0), tangency (G1) or curvature (G2), as a dedicated surface
//! plug-in does. Named for the awning the Romans drew over the Colosseum,
//! one sheet across an opening of any shape.
//!
//! The method: a tensor-product B-spline over a parameter square. Four
//! sides meeting at real corners are its edges, each a row of control
//! points fitted to its side ([`fit`]); any other boundary, of one side
//! or twelve, is laid into the square ([`lay`]) and the surface trimmed
//! by it ([`trim`]). The control points are first chosen to bend as
//! little as possible (thin-plate energy, [`energy`]) while the surface
//! meets the sides and turns into the neighbours' tangent planes: sparse
//! linear solves ([`band`]; a trimmed fill laid at its own lengths held
//! tangent by the normal part of its derivative across alone, x, y and z
//! solved together by nested dissection, [`net`]), knots refined until
//! the boundary and the tangency are within tolerance, a four-sided
//! fill's everywhere, a trimmed fill's where its sides are missed
//! ([`fill()`]); then faired, moved along their normals
//! until the surface's mean curvature is harmonic, ΔH = 0 (Schneider and
//! Kobbelt's fairness equation, [`fair`]), which keeps spheres and
//! cylinders exactly, as no bending energy does. It replaces FreeCAD's
//! Filling (OpenCASCADE's plate solver), whose surfaces ripple and carry
//! heavy control nets, and on a hole round a pipe or across most of a
//! ball miss it by millimetres. A junction of four tubes fills in a
//! tenth of a second.
//!
//! The crate is pure geometry and knows no engine:
//! `cad-features` samples the boundary, calls it, and builds the surface
//! from the answer.
//!
//! It also meshes any trimmed B-spline face for drawing ([`mesh`]):
//! its own fills and every
//! other feature's, in milliseconds where OpenCASCADE's mesher took a
//! tenth to half a second a face.
//!
//! Every fill is then refitted onto the lightest degree-5 net that keeps its shape and meets its
//! sides and guides as the solve did, its knots where the shape needs them ([`light`]; not a
//! four-sided fill met in curvature, which is solved at degree 5 to begin with, nor a developed
//! fill, solved as quintics from 16 spans for the same reason).
//!
//! Stages 1 (four sides), 2 (any number, one trimmed surface), 3 (guide
//! curves and points inside the hole the fill passes through, [`guide`],
//! [`fill_through`]) and 4 (curvature, G2: the normal
//! part of the second derivative across a side held to the face beside's
//! bend) are built, and fills between sides that do not meet, free
//! between them, on a boundary developed at its own lengths where no
//! projection sees it ([`Options::open`]). Then the long
//! tail of corners and wild loops.

pub mod band;
pub mod bspline;
pub mod energy;
pub mod fair;
pub mod fill;
pub mod fit;
mod gordon;
pub mod guide;
pub mod lay;
pub mod light;
pub mod mesh;
pub mod net;
mod share;
pub mod skin;
pub mod trim;

pub use bspline::Surface;

pub use fill::{Fill, FreeReport, Options, Report, Side, SideReport, fill, fill_through};
pub use guide::{Guide, GuideReport};
pub use skin::{Patch, Pull, Run, Section, Skin, SkinOptions, SkinReport, skin};

/// What can go wrong, in words a user can be shown.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum Error {
    #[error("a fill needs at least one side")]
    Sides,
    #[error("the boundary folds over itself however it is laid flat")]
    Folds,
    #[error("side {0} has too few points")]
    FewPoints(usize),
    #[error("side {0} has {1} normals for {2} points")]
    Normals(usize, usize, usize),
    #[error("side {0} has {1} parameters for {2} points")]
    Params(usize, usize, usize),
    #[error("side {0} has {1} directions beside it for {2} points")]
    Beside(usize, usize, usize),
    #[error("side {0} has {1} curvatures for {2} points")]
    Curvature(usize, usize, usize),
    #[error("sides {0} and {1} do not meet: {2} mm apart")]
    Open(usize, usize, f64),
    #[error("side {0} has no length")]
    Degenerate(usize),
    #[error("guide {0} has no points")]
    GuidePoints(usize),
    #[error("the degree must be 2 to 7, not {0}")]
    Degree(usize),
    #[error("the surface has no solution (the system is not positive definite)")]
    Singular,
    #[error("a surface across curves needs two or more sections")]
    FewSections,
    #[error("section {0} has no curves")]
    SectionEmpty(usize),
    #[error("the sections are closed and open: pick all closed or all open")]
    SectionsMixed,
    #[error("guide {0} does not reach section {1}: {2:.3} mm off")]
    GuideOff(usize, usize, f64),
    #[error("guide {0} crosses the sections out of their order")]
    GuideOrder(usize),
}
