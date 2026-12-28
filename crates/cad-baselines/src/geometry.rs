//! Curves and surfaces as the app describes them (`cases/geometry.json`), made in
//! OCCT and evaluated: points, derivatives, normals, their range, an edge's
//! length and a face's area; or why one is refused.

use crate::{Baseline, cases};
use cad_occt::geom::{Curve, Surface};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct Cases {
    pub curves: Vec<CurveCase>,
    pub surfaces: Vec<SurfaceCase>,
}

#[derive(Deserialize)]
pub struct CurveCase {
    pub name: String,
    pub curve: Curve,
    /// Where it is evaluated.
    pub at: Vec<f64>,
    /// The edge measured.
    pub span: [f64; 2],
}

#[derive(Deserialize)]
pub struct SurfaceCase {
    pub name: String,
    pub surface: Surface,
    pub at: Vec<[f64; 2]>,
    /// The face measured.
    pub patch: [f64; 4],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CurveRec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    pub values: Vec<[f64; 3]>,
    pub derivatives: Vec<[f64; 3]>,
    pub range: [f64; 2],
    pub closed: bool,
    pub periodic: bool,
    pub length: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SurfaceRec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    pub values: Vec<[f64; 3]>,
    /// None where it has none (a cone's apex).
    pub normals: Vec<Option<[f64; 3]>>,
    pub bounds: [f64; 4],
    pub area: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evaluated {
    pub curves: Vec<CurveRec>,
    pub surfaces: Vec<SurfaceRec>,
}

fn curve(c: &CurveCase) -> CurveRec {
    let name = c.name.clone();
    let h = match c.curve.to_occt() {
        Ok(h) => h,
        Err(e) => {
            return CurveRec {
                name,
                refused: Some(e.to_string()),
                ..Default::default()
            };
        }
    };
    let (first, last, closed, periodic) = h.range().expect("its range");
    let edge = h.edge(c.span[0], c.span[1]).expect("an edge of it");
    CurveRec {
        name,
        refused: None,
        values: (c.at.iter())
            .map(|&t| h.value(t).expect("a point"))
            .collect(),
        derivatives: (c.at.iter())
            .map(|&t| h.d1(t).expect("a slope").1)
            .collect(),
        range: [first, last],
        closed,
        periodic,
        length: edge.describe().expect("described").edges[0].length,
    }
}

fn surface(c: &SurfaceCase) -> SurfaceRec {
    let name = c.name.clone();
    let h = match c.surface.to_occt() {
        Ok(h) => h,
        Err(e) => {
            return SurfaceRec {
                name,
                refused: Some(e.to_string()),
                ..Default::default()
            };
        }
    };
    let face = h.face(c.patch).expect("a face over its patch");
    SurfaceRec {
        name,
        refused: None,
        values: (c.at.iter())
            .map(|&[u, v]| h.value(u, v).expect("a point"))
            .collect(),
        normals: c.at.iter().map(|&[u, v]| h.normal(u, v).ok()).collect(),
        bounds: h.bounds().expect("its bounds"),
        area: face.mass_properties().expect("measured").area,
    }
}

impl Baseline for Evaluated {
    const NAME: &'static str = "geometry";
    const TOLERANCE: f64 = 1e-9;

    fn now() -> Evaluated {
        let cases: Cases = cases(Self::NAME);
        Evaluated {
            curves: cases.curves.iter().map(curve).collect(),
            surfaces: cases.surfaces.iter().map(surface).collect(),
        }
    }
}
