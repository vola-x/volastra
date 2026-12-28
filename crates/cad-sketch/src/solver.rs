//! Abstraction over "who solves". Today the only implementation is the kernel
//! (through `cad-kernel`'s `sketch_*` calls, wired up in the app). The
//! trait exists so an in-process planegcs port can be dropped in for low
//! latency drags without touching tools or the UI.

use cad_protocol::sketch::{GeoId, Point2, PointPos, SketchOp, SketchState, SolveReport};

pub trait SolverBackend {
    /// Applies ops and returns the new state (geometry positions after solving).
    fn apply(&mut self, name: &str, ops: Vec<SketchOp>) -> Result<SketchState, String>;
    /// Moves a point during a drag, without creating an undo step.
    fn move_point(&mut self, geo: GeoId, pos: PointPos, to: Point2) -> Result<SketchState, String>;
    fn solve(&mut self) -> Result<SolveReport, String>;
}
