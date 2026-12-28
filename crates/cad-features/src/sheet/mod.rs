//! Sheet metal: a
//! solid body that also says it is a sheet.
//!
//! The folded solid is the body, so picks, naming, STEP, mass and assemblies
//! know nothing of this. [`Sheet`] is what they do not need and the flat does:
//! the thickness, the rule for a bend's length, and each bend as geometry.
//! A bend is found again by its axis and radius, not by element names, so it
//! survives a Cut or a Hole, and [`Sheet::moved`] carries it with its body.

mod base;
mod checks;
mod closed_corner;
mod corners;
mod dxf;
mod flange;
mod fold;
mod hem;
mod normal_cut;
mod notch;
mod tab;
mod unfold;

pub use base::{BaseFlange, SheetSide, base_flange};
pub use checks::{Checked, Finding, FindingKind, LimitsUsed, sheet_checks};
pub use closed_corner::{ClosedCorner, CornerMeet, closed_corner};
pub(crate) use corners::across_normal;
pub use corners::{
    BreakCorner, CornerKind, CornerRelief, ReliefShape, break_corner, corner_relief,
};
pub use dxf::{
    Entity as FlatEntity, FlatLayout, LaidBend, LaidCorner, flat_entities, flat_layout, flats_dxf,
};
pub use flange::{EdgeFlange, FlangeFrom, FlangePosition, ReliefKind, edge_flange, flange_handle};
pub use fold::{Jog, LinePosition, SketchedBend, jog, sketched_bend};
pub use hem::{Hem, HemKind, ROLLED, TEARDROP, hem};
pub use normal_cut::{NormalCut, normal_cut};
pub use notch::{BendNotch, NOTCH_DEPTH, NotchShape, bend_notch};
pub use tab::{Tab, tab};
pub use unfold::{
    Flat, FlatBend, FlatOutline, LaidEdge, Unfold, arrange, bend_faces, flat_outline, unfold,
};

use cad_core::sheet_metal::{BendError, BendLength, BendRule, BendShape};
use cad_occt::Matrix;
use serde::{Deserialize, Serialize};

/// Bends given a rule of their own, by id. Kept as the document's, not the sheet's:
/// the flat reads them and nothing rebuilds for them. A cut drawn
/// as the flat lands by them, so it keeps its own copy, and rebuilds when they change.
pub type BendRules = std::collections::BTreeMap<u64, BendRule>;

/// One bend as it was made: what finds it again and what lays it out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetBend {
    /// Lasting through rebuilds: the feature that made it and its place in
    /// that feature. What a bend's own rule is kept by.
    pub id: u64,
    /// A point on its axis.
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    /// Its inner radius, mm; the outer face is this and the thickness.
    pub radius: f64,
    /// Degrees from flat, the whole of it, though a Cut may leave a piece of
    /// it: a typed allowance is for the whole bend.
    pub angle: f64,
    /// How far along its axis it runs, measured from `origin`, as it was made.
    /// What tells two bends on one axis apart, as two flanges on one edge at
    /// different angles are. A move or a mirror carries it as it is, the origin
    /// and axis going with the body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<[f64; 2]>,
    /// The feature that made it, for a panel to say so; a copy's is its source's.
    #[serde(default)]
    pub made_by: u64,
    /// The reliefs cut where it ends inside a panel's edge, up to two: what the checks
    /// hold to their limits (`checks`). A corner of two bends has none here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reliefs: Vec<BendRelief>,
}

/// A relief where a bend ends inside a panel's edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BendRelief {
    /// mm.
    pub width: f64,
    /// How far it runs past where the bend starts, mm.
    pub depth: f64,
}

/// What makes a solid body a sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    /// mm.
    pub thickness: f64,
    /// A bend's length unless it has a rule of its own.
    pub rule: BendRule,
    /// The inner radius a new bend takes unless it has its own, mm.
    #[serde(default)]
    pub radius: f64,
    pub bends: Vec<SheetBend>,
    /// A point on the face that stays where it is when the sheet lies flat.
    /// A piece of a Cut without that face lies flat from its largest.
    pub root: [f64; 3],
}

impl Sheet {
    /// As moved by `m` with its body: a move, a pattern's copy or a mirror's
    /// image. A mirror only turns the axis over, and an axis has no sense.
    pub fn moved(&self, m: &Matrix) -> Sheet {
        let mut out = self.clone();
        out.root = point(m, self.root);
        for b in &mut out.bends {
            b.origin = point(m, b.origin);
            b.axis = direction(m, b.axis);
        }
        out
    }

    /// A copy's bends, each with an id of its own: one bend of the source
    /// and its copy can be told apart once one is given a rule.
    pub fn copied(&self, m: &Matrix, copy: u64) -> Sheet {
        let mut out = self.moved(m);
        for b in &mut out.bends {
            b.id = cad_topo::IdHasher::new("sheet.bend.copy")
                .number(b.id)
                .number(copy)
                .finish()
                .0 as u64;
        }
        out
    }

    /// A bend's length under its own rule or the sheet's.
    pub fn length_of(
        &self,
        bend: &SheetBend,
        own: Option<&BendRule>,
    ) -> Result<BendLength, BendError> {
        BendShape::new(bend.angle, bend.radius, self.thickness)?.length(own.unwrap_or(&self.rule))
    }
}

pub(crate) fn point(m: &Matrix, p: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (r, o) in out.iter_mut().enumerate() {
        *o = m[4 * r] * p[0] + m[4 * r + 1] * p[1] + m[4 * r + 2] * p[2] + m[4 * r + 3];
    }
    out
}

pub(crate) fn direction(m: &Matrix, d: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (r, o) in out.iter_mut().enumerate() {
        *o = m[4 * r] * d[0] + m[4 * r + 1] * d[1] + m[4 * r + 2] * d[2];
    }
    out
}

/// `a` after `b`.
pub(crate) fn compose(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [0.0; 12];
    for r in 0..3 {
        for c in 0..3 {
            out[4 * r + c] = a[4 * r] * b[c] + a[4 * r + 1] * b[4 + c] + a[4 * r + 2] * b[8 + c];
        }
        out[4 * r + 3] =
            a[4 * r] * b[3] + a[4 * r + 1] * b[7] + a[4 * r + 2] * b[11] + a[4 * r + 3];
    }
    out
}

/// A rigid motion undone: a rotation's transpose, and its offset turned back.
pub(crate) fn undone(m: &Matrix) -> Matrix {
    let mut out = [0.0; 12];
    for r in 0..3 {
        for c in 0..3 {
            out[4 * r + c] = m[4 * c + r];
        }
    }
    for r in 0..3 {
        out[4 * r + 3] = -(out[4 * r] * m[3] + out[4 * r + 1] * m[7] + out[4 * r + 2] * m[11]);
    }
    out
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A length as a reason gives it: to a thousandth, no noughts after it.
fn trimmed(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

pub(crate) fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn scaled(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(crate) fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let n = norm(a);
    (n.is_finite() && n > 1e-12).then(|| scaled(a, 1.0 / n))
}
