//! Hem: an edge folded back on itself, to stiffen it or
//! take a sharp edge away. It is a flange past the point an Edge Flange stops, built by
//! the same steps and the same record, so it lies flat and takes a bend's own rule as any
//! bend does. A deduction means nothing this far round: Bend Data takes a K or an allowance.
//!
//! By kind, with `r` the inner radius and `t` the thickness:
//!
//! ```text
//! closed    180°, a small r, the straight L − (r + t)
//! open      180°, r half the gap, the straight L − (r + t)
//! teardrop  past 180°, r typed, the straight L
//! rolled    past 180°, r typed, no straight
//! ```
//!
//! `L` for a closed and an open hem is how far it reaches back from the fold's outer face,
//! which is what a drawing dimensions. A closed hem keeps a small gap: touching faces
//! would make one solid of the sheet and its fold, which would not unfold.
//!
//! Material inside keeps the fold's outer face where the edge was (`s = r + t`). Outside,
//! the bend starts at the edge (`s = 0`).

use super::flange::{EdgeFlange, FlangeFrom, FlangePosition, HemFold, ReliefKind, build_flanges};
use crate::bodies::Bodies;
use crate::resolve::Cx;
use crate::target::Target;
use cad_model::{BuildError, ObjectId};
use cad_occt::Cancel;
use cad_words::features::sheet_hem as words;
use serde::{Deserialize, Serialize};

/// How an edge is folded back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HemKind {
    #[default]
    Closed,
    Open,
    Teardrop,
    Rolled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hem {
    pub base: ObjectId,
    /// Straight edges at the end of a panel.
    pub edges: Vec<Target>,
    #[serde(default)]
    pub hem: HemKind,
    /// mm: by kind, as this file's header says; a rolled hem has none.
    #[serde(default)]
    pub length: f64,
    /// An open hem's gap, mm; none: the thickness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f64>,
    /// Inner radius, mm; none: a twentieth of the thickness for a closed hem, the
    /// thickness for a teardrop or a rolled one. An open hem's comes from its gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// Degrees from flat, a teardrop's or a rolled hem's; none: [`TEARDROP`], [`ROLLED`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// The bend starts at the edge, rather than the fold's outer face staying there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    #[serde(default)]
    pub start_offset: f64,
    #[serde(default)]
    pub end_offset: f64,
    #[serde(default)]
    pub relief: ReliefKind,
}

/// A teardrop's angle unless typed, degrees.
pub const TEARDROP: f64 = 200.0;
/// A rolled hem's angle unless typed, degrees.
pub const ROLLED: f64 = 270.0;

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

/// Its inner radius, angle in degrees and straight, for a sheet of `t`.
fn sizes_of(x: &Hem, t: f64) -> Result<(f64, f64, f64), BuildError> {
    let positive = |v: Option<f64>, why: cad_words::Msg| match v {
        Some(v) if !v.is_finite() || v <= 0.0 => Err(refuse(words::BAD_SIZE, why)),
        _ => Ok(()),
    };
    positive(x.gap, words::A_HEMS_GAP_MUST_BE_MORE)?;
    positive(x.radius, words::A_HEMS_RADIUS_MUST_BE_MORE)?;
    let past = |angle: f64, most: f64, why: cad_words::Msg| {
        if angle.is_finite() && angle > 180.0 && angle <= most {
            Ok(angle)
        } else {
            Err(refuse(words::BAD_ANGLE, why))
        }
    };
    let (r, angle) = match x.hem {
        HemKind::Closed => (x.radius.unwrap_or(t / 20.0), 180.0),
        HemKind::Open => (x.gap.unwrap_or(t) / 2.0, 180.0),
        HemKind::Teardrop => (
            x.radius.unwrap_or(t),
            past(
                x.angle.unwrap_or(TEARDROP),
                270.0,
                words::A_TEARDROPS_ANGLE_IS_MORE_THAN,
            )?,
        ),
        HemKind::Rolled => (
            x.radius.unwrap_or(t),
            past(
                x.angle.unwrap_or(ROLLED),
                350.0,
                words::A_ROLLED_HEMS_ANGLE_IS_MORE,
            )?,
        ),
    };
    let height = match x.hem {
        HemKind::Closed | HemKind::Open => x.length - (r + t),
        HemKind::Teardrop => x.length,
        HemKind::Rolled => 0.0,
    };
    if x.hem != HemKind::Rolled && height <= 1e-6 {
        let least = match x.hem {
            HemKind::Teardrop => 0.0,
            _ => r + t,
        };
        return Err(refuse(
            words::TOO_SHORT,
            words::a_hem_this_short_has_no(super::trimmed(least)),
        ));
    }
    Ok((r, angle, height))
}

/// Folds each edge back.
pub fn hem(feature: u64, x: &Hem, cx: &Cx<'_>, cancel: &Cancel) -> Result<Bodies, BuildError> {
    if x.edges.is_empty() {
        return Err(refuse(words::NO_EDGES, words::PICK_THE_EDGES_TO_HEM));
    }
    let thickness = x
        .edges
        .first()
        .and_then(|e| cx.as_last(e).on(cx.bodies).0)
        .and_then(|b| b.sheet.as_deref())
        .map(|s| s.thickness)
        .ok_or_else(|| refuse(words::NOT_SHEET_METAL, words::HEM_WORKS_ON_A_SHEET_METAL))?;
    let (r, angle, height) = sizes_of(x, thickness)?;
    let flange = EdgeFlange {
        base: x.base,
        edges: x.edges.clone(),
        length: height,
        angle,
        from: FlangeFrom::Tangent,
        position: FlangePosition::MaterialInside,
        flip: x.flip,
        radius: Some(r),
        start_offset: x.start_offset,
        end_offset: x.end_offset,
        relief: x.relief,
        relief_width: None,
        relief_depth: None,
        gap: 1.0,
    };
    build_flanges(
        feature,
        &flange,
        Some(HemFold {
            outside: x.outside,
            height,
        }),
        cx,
        cancel,
    )
}
