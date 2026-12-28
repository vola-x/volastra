//! Lofts and sweeps (`cpp/sweeps.cpp`): FreeCAD's
//! Part::Loft and Part::Sweep over OCCT's ThruSections and MakePipeShell,
//! with the profiles FreeCAD prepares for them; the app's kernel's guided
//! loft (`loftguides.py`, ported); and what the profiles' holes make
//! (`sweeps.hole_solids`), for taking out. Each returns its history as an
//! [`Operation`] for naming. Every one works on private copies of what it
//! is given: OCCT writes into what it lofts or sweeps.

use crate::ops::{decode, stopped};
use crate::sweeps_ffi::ffi as sys;
use crate::{Cancel, Kind, Operation, Result, Shape, failed};

/// How a loft goes through its sections (FreeCAD's Part::Loft).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoftOptions {
    /// A solid (its ends closed), else a shell.
    pub solid: bool,
    /// Straight between sections rather than smooth through them.
    pub ruled: bool,
    /// Back from the last section to the first.
    pub closed: bool,
    /// The surfaces' largest degree (Part::Loft's MaxDegree, 5).
    pub max_degree: i32,
}

impl Default for LoftOptions {
    fn default() -> Self {
        LoftOptions {
            solid: true,
            ruled: false,
            closed: false,
            max_degree: 5,
        }
    }
}

/// A loft through `profiles` in order (FreeCAD's makeElementLoft: each
/// profile prepared as its prepareProfiles prepares one: one face's outer
/// wire turned forward, edges joined into a wire, one wire or one vertex),
/// or, with `guides`, the app's guided loft through each profile's one
/// wire and the plain loft's sections between them moved onto the guides
/// (each guide a chain of curves). With `hole`, the loft of the profiles'
/// `hole`-th chain of holes instead (`sweeps.hole_solids`: every profile
/// one face, as many holes each), a solid. Inputs: the profiles, in order.
pub fn loft(
    profiles: &[&Shape],
    guides: &[&Shape],
    options: LoftOptions,
    hole: Option<u32>,
    cancel: &Cancel,
) -> Result<Operation> {
    let p = Shape::compound(profiles.iter().copied())?;
    let g = Shape::compound(guides.iter().copied())?;
    sys::loft_made(
        p.raw(),
        g.raw(),
        options.solid,
        options.ruled,
        options.closed,
        options.max_degree,
        hole.map_or(-1, |h| h as i32),
        cancel.raw(),
    )
    .map(decode)
    .map_err(stopped(cancel))
}

/// How a sweep turns its profile at a sharp corner of its path
/// (BRepBuilderAPI_TransitionMode).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transition {
    /// The profile carried on round the corner.
    Transformed,
    /// Mitred, as the kernel sweeps (Part::Sweep's "Right corner").
    #[default]
    RightCorner,
    Round,
}

/// `profiles` swept along `path` (FreeCAD's makeElementPipeShell: the
/// path's edges, in its order, joined into one wire; each profile prepared
/// as a loft's; `frenet` the Frenet trihedron, else the corrected one),
/// closed into a solid when `solid` asks. With `hole`, the sweep of the
/// one profile's `hole`-th hole along the path as the kernel's holes take
/// it (`Part.__sortEdges__`, `Wire.makePipeShell`), a solid. Inputs: the
/// path, then the profiles.
pub fn sweep(
    path: &Shape,
    profiles: &[&Shape],
    frenet: bool,
    transition: Transition,
    solid: bool,
    hole: Option<u32>,
    cancel: &Cancel,
) -> Result<Operation> {
    let p = Shape::compound(profiles.iter().copied())?;
    let mode = match transition {
        Transition::Transformed => 0,
        Transition::RightCorner => 1,
        Transition::Round => 2,
    };
    sys::pipe_made(
        path.raw(),
        p.raw(),
        frenet,
        mode,
        solid,
        hole.map_or(-1, |h| h as i32),
        cancel.raw(),
    )
    .map(decode)
    .map_err(stopped(cancel))
}

/// How many chains of holes the profiles' holes make (`sweeps.hole_solids`):
/// each profile one face; a sweep's are its first's holes, a loft's
/// (`loft`) its profiles' holes chained, each to the nearest; none where a
/// profile is not one face, no profile has a hole, or (a loft) their
/// numbers differ.
pub fn hole_chains(profiles: &[&Shape], loft: bool) -> u32 {
    match Shape::compound(profiles.iter().copied()) {
        Ok(p) => sys::hole_chains(p.raw(), loft),
        Err(_) => 0,
    }
}

/// `edges`' edges joined into wires as FreeCAD's makeElementWires joins
/// them (in map order, each wire fixed): one wire or a compound of them.
/// Input 0 is `edges`; each wire edge links (modified) to the edge it was.
pub fn wires(edges: &Shape) -> Result<Operation> {
    sys::wires_made(edges.raw()).map(decode).map_err(failed)
}

/// The elements `indices` (1-based) of `kind` of `shape`, as they are in
/// it, in a compound of their own, each of their elements linked to its
/// place in `shape` ([`crate::Relation::Same`]): a sweep's path picked as
/// some of a sketch's curves or a body's edges, their ids kept. Input 0 is
/// `shape`.
pub fn sub_shapes(shape: &Shape, kind: Kind, indices: &[u32]) -> Result<Operation> {
    sys::sub_shapes_made(shape.raw(), kind as u8, indices)
        .map(decode)
        .map_err(failed)
}

/// `count` points along edge `edge` (1-based) of `shape` at equal lengths,
/// its ends included: FreeCAD's `Edge.discretize(Number=count)`
/// (`GCPnts_UniformAbscissa`), for a guide or a path that is lit; [`Shape::edge_points`] spaces them
/// by the curve's parameter instead.
pub fn edge_discretized(shape: &Shape, edge: u32, count: u32) -> Result<Vec<[f64; 3]>> {
    sys::edge_discretized(shape.raw(), edge, count)
        .map(|v| {
            v.as_slice()
                .chunks_exact(3)
                .map(|p| [p[0], p[1], p[2]])
                .collect()
        })
        .map_err(failed)
}
