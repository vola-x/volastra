//! Cut while it runs (it replaced Split): bodies, solids and surfaces
//! alike, cut into pieces, each kept piece a body of its own, the pieces
//! clicked deleted. GPUI-free.
//!
//! - Standard: one tool (a sketch, swept square to its plane through
//!   all; a plane; a face: a flat one its plane, a surface's its surface;
//!   a body's Outliner row; one curve of a 3D sketch, Freeform's Curves',
//!   swept through all along the view as Cut began) cuts
//!   the bodies picked; then the pieces to delete.
//! - Mutual: the bodies picked cut each other; then the pieces to delete.
//!
//! What it takes is its contract's (`cad_tools::CUT`): three boxes,
//! picked, lit and listed by the one panel, carried into these fields by
//! `tool_bind`. A deleted piece is a point on it, which
//! the kernel finds again on every rebuild; the view shows it faint
//! (`show_ghost`, as Delete Body's bodies) and a click on it brings it
//! back. The kernel says which piece is which (`FeatureResult::pieces`):
//! what object each is, the body it was cut from, and the points that
//! delete it.

use crate::tool_words::CutMode;
use cad_core::ids::ObjectName;
use cad_protocol::methods::feature::{CutPiece, ElementRef};

/// A Cut running.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cut {
    pub mode: CutMode,
    pub tool: Option<ElementRef>,
    /// As picked, then as the kernel names them (`built`).
    pub bodies: Vec<ObjectName>,
    /// A point on each piece deleted (mm), as clicked.
    pub delete: Vec<[f64; 3]>,
    /// The kernel's last word on its pieces.
    pub pieces: Vec<CutPiece>,
    /// The way the view looked as Cut began, a unit from the eye: what a curve that cuts
    /// is swept along, sent with every build and kept by the feature; an
    /// edit takes the feature's.
    pub view: Option<[f64; 3]>,
}

/// Whether two points of `delete` are one: one the kernel says back is
/// read a last digit off what was sent (serde_json parses a double up to
/// one ULP off without its `float_roundtrip`).
fn same(a: &[f64; 3], b: &[f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

/// Whether `list` has `p`, as `same` says.
fn has(list: &[[f64; 3]], p: &[f64; 3]) -> bool {
    list.iter().any(|q| same(q, p))
}

/// Whether the kernel says piece `q` holds the point `x`.
pub fn holds(q: &CutPiece, x: &[f64; 3]) -> bool {
    has(&q.points, x)
}

impl Cut {
    /// Started with nothing: standard, waiting for what cuts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Mutual, the bodies that cut each other.
    pub fn mutual(bodies: Vec<ObjectName>) -> Self {
        Self {
            mode: CutMode::Mutual,
            bodies,
            ..Self::default()
        }
    }

    /// Standard, with what cuts and what it cuts, as far as known.
    pub fn standard(tool: Option<ElementRef>, bodies: Vec<ObjectName>) -> Self {
        Self {
            tool,
            bodies,
            ..Self::default()
        }
    }

    /// Whether the kernel said no piece holds these points any more (one
    /// clicked since is not built yet).
    pub fn is_lost(&self, points: &[[f64; 3]]) -> bool {
        self.pieces
            .iter()
            .any(|q| q.object.is_none() && points.iter().all(|p| has(&q.points, p)))
    }
}

pub fn waiting(c: &Cut) -> bool {
    match c.mode {
        CutMode::Standard => c.tool.is_none() || c.bodies.is_empty(),
        CutMode::Mutual => c.bodies.len() < 2,
    }
}

/// Standard or mutual (`feature.option {"mode"}`): what cuts goes
/// (mutual has no tool), the pieces with it; the bodies stay.
pub fn set_mode(c: &mut Cut, mode: CutMode) -> bool {
    if c.mode == mode {
        return false;
    }
    c.mode = mode;
    c.delete.clear();
    c.pieces.clear();
    if mode == CutMode::Mutual {
        c.tool = None;
    }
    true
}

/// A build came back (`still`: nothing newer is on its way): the bodies
/// as the kernel names them (some may have been picked on the preview: a
/// piece), and its pieces.
pub fn built(c: &mut Cut, still: bool, bodies: Vec<ObjectName>, pieces: &[CutPiece]) {
    if !still {
        return;
    }
    if !bodies.is_empty() {
        c.bodies = bodies;
    }
    c.pieces = pieces.to_vec();
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::ids::ElementName;

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    /// A Cut waits for what cuts and its bodies (two in mutual), then
    /// builds (its call, `tool_bind::call_of`); switching mode keeps the bodies and drops the tool
    /// and the pieces; edited, a point the kernel finds no piece for is
    /// lost, one held a digit off is the piece's.
    #[test]
    fn its_modes_spec_and_lost_points() {
        let mut c = Cut::standard(Some(r("Sketch", "")), vec![]);
        assert!(waiting(&c));
        c.bodies.push("Pad".into());
        c.delete.push([1.0, 1.0, 1.0]);
        assert!(!waiting(&c));
        assert!(set_mode(&mut c, CutMode::Mutual));
        assert_eq!((c.tool.as_ref(), c.delete.len()), (None, 0));
        assert!(waiting(&c), "mutual: two bodies");
        c.bodies.push("Rib".into());
        assert!(!waiting(&c));
        let mut c = Cut {
            mode: CutMode::Standard,
            tool: Some(r("Plane", "")),
            bodies: vec!["Pad".into()],
            delete: vec![[9.0, 9.0, 9.0], [5.0, 0.0, 0.0]],
            ..Cut::default()
        };
        built(
            &mut c,
            true,
            vec![],
            &[
                CutPiece {
                    points: vec![[9.0, 9.0, 9.0]],
                    ..Default::default()
                },
                CutPiece {
                    object: Some("Piece001".into()),
                    body: Some("Pad".into()),
                    points: vec![[5.000000000000001, 0.0, 0.0]],
                },
            ],
        );
        assert!(c.is_lost(&[[9.0, 9.0, 9.0]]));
        assert!(!c.is_lost(&[[5.0, 0.0, 0.0]]));
        assert!(holds(&c.pieces[1], &[5.0, 0.0, 0.0]));
    }
}
