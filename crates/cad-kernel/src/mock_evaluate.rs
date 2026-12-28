//! The mock kernel's evaluations: every body it has is the
//! 10 mm cube it tessellates (`cube_tessellation`), so its mass properties
//! are the cube's, inertia too. It has no element
//! geometry to measure between.
//!
//! Sections (`part.sections`): with no solids to
//! cut, the mock answers as FreeCAD cuts the surface showcase's wing,
//! from the planform it is built on (`showcase::wing_outline`), for any
//! part: the whole section (its elevons' bays not cut out) as the first
//! body asked about, across a span along the part's X (the showcase's).
//! A span along another axis cuts nothing.

use cad_core::document::DocumentState;
use cad_core::ids::ObjectName;
use cad_core::mass::{Empty, Printed};
use cad_protocol::evaluate::{
    BodyMass, MAX_STATIONS, MassPropertiesParams, MassPropertiesResult, Outline, SectionsParams,
    SectionsResult, StationCut,
};
use cad_words::kernel::mock_evaluate as words;

/// Points along each surface of a mock section.
const SECTION_POINTS: usize = 41;
/// The kernel's default spacing (`handlers/evaluate.py`): every twentieth
/// of the extent, a kink's cuts this share of it apart.
const SECTION_STEP: f64 = 1.0 / 20.0;
const SECTION_GAP: f64 = 0.0005;

/// The stations the kernel would cut at by default.
fn default_stations(lo: f64, hi: f64, kinks: &[f64]) -> Vec<f64> {
    let size = hi - lo;
    let gap = SECTION_GAP * size;
    let n = (1.0 / SECTION_STEP).round() as usize;
    let mut out = vec![0.5 * (lo + hi), lo + gap, hi - gap];
    out.extend((1..n).map(|i| lo + size * i as f64 / n as f64));
    for k in kinks {
        out.extend([k - gap, k + gap]);
    }
    out.retain(|s| *s >= lo + 0.5 * gap && *s <= hi - 0.5 * gap);
    out.sort_by(f64::total_cmp);
    out.dedup_by(|b, a| *b - *a < 0.25 * gap);
    out
}

pub(crate) fn sections(
    tree: &DocumentState,
    p: &SectionsParams,
) -> Result<SectionsResult, cad_words::Text> {
    let bodies: Vec<&ObjectName> = tree
        .part
        .iter()
        .flat_map(|p| &p.bodies)
        .map(|b| &b.name)
        .collect();
    let body = match &p.bodies {
        None => bodies.first().copied(),
        Some(asked) => asked.iter().find(|a| bodies.contains(a)),
    }
    .ok_or(words::NONE_OF_THOSE_BODIES_IS_IN)?
    .clone();
    let span = match p.span {
        None => [1.0, 0.0, 0.0],
        Some(v) => {
            let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if n <= 0.0 {
                return Err(words::THE_SPAN_DIRECTION_HAS_NO_LENGTH.into());
            }
            v.map(|x| x / n)
        }
    };
    let half = crate::showcase::MOCK_WING_SPAN;
    let along_x = span[0].abs() > 1.0 - 1e-9;
    let [e0, e1] = crate::showcase::MOCK_ELEVON;
    let kinks = if along_x {
        vec![-e1, -e0, e0, e1]
    } else {
        vec![]
    };
    let stations = match &p.stations {
        Some(s) if s.len() > MAX_STATIONS => {
            return Err(words::at_most_max_stations_stations_can(MAX_STATIONS));
        }
        Some(s) => {
            let mut s = s.clone();
            s.sort_by(f64::total_cmp);
            s
        }
        None => default_stations(-half, half, &kinks),
    };
    let stations = stations
        .into_iter()
        .map(|at| StationCut {
            at,
            outlines: along_x
                .then(|| crate::showcase::wing_outline(at * span[0], SECTION_POINTS))
                .flatten()
                .map(|points| Outline {
                    body: body.clone(),
                    closed: true,
                    points,
                })
                .into_iter()
                .collect(),
        })
        .collect();
    Ok(SectionsResult {
        span,
        extent: [-half, half],
        kinks,
        simplified: false,
        stations,
    })
}

/// The mock's cube, as `cube_tessellation(10.0)` draws it.
const CUBE_MM: f64 = 10.0;

/// A diagonal tensor.
fn diagonal(v: f64) -> [[f64; 3]; 3] {
    [[v, 0.0, 0.0], [0.0, v, 0.0], [0.0, 0.0, v]]
}

/// Where the cube has no plastic, printed standing on its bottom: the box its
/// walls and its solid layers leave, less the infill in it.
fn cube_empty(p: &Printed) -> Empty {
    let a = CUBE_MM;
    let (low, high) = (
        f64::from(p.bottom) * p.layer - a / 2.0,
        a / 2.0 - f64::from(p.top) * p.layer,
    );
    let (w, h) = ((a - 2.0 * p.wall()).max(0.0), (high - low).max(0.0));
    let volume = w * w * h * (1.0 - p.infill);
    let (across, up) = (
        volume * (w * w + h * h) / 12.0,
        volume * (w * w + w * w) / 12.0,
    );
    Empty {
        volume,
        centre: [0.0, 0.0, (low + high) / 2.0],
        inertia: [[across, 0.0, 0.0], [0.0, across, 0.0], [0.0, 0.0, up]],
    }
}

pub(crate) fn mass_properties(
    tree: &DocumentState,
    p: &MassPropertiesParams,
) -> MassPropertiesResult {
    let a = CUBE_MM;
    let cube = |name: &ObjectName, solid: bool, print: Option<&Printed>| BodyMass {
        body: name.clone(),
        volume: solid.then_some(a.powi(3)),
        area: 6.0 * a * a,
        centre: [0.0; 3],
        // about its centre at unit density: a solid cube's
        // V·a²/6 (mm⁵); its six faces by area, 5a⁴/3 (mm⁴)
        inertia: diagonal(if solid {
            a.powi(5) / 6.0
        } else {
            5.0 * a.powi(4) / 3.0
        }),
        mass: None,
        empty: print.filter(|_| solid).map(cube_empty),
    };
    let bodies = tree
        .part
        .iter()
        .flat_map(|p| &p.bodies)
        .map(|b| {
            cube(
                &b.name,
                b.kind == cad_core::document::BodyKind::Solid,
                p.printed.get(&b.name),
            )
        })
        .collect();
    // an assembly's parts, a cube each body
    let parts = tree
        .assembly
        .iter()
        .flat_map(|a| &a.parts)
        .map(|(key, part)| {
            let printed = p.parts_printed.get(key);
            let of = |i: usize| printed.and_then(|v| v.get(i)?.as_ref());
            let bodies = part.bodies.iter().enumerate();
            (
                key.clone(),
                bodies.map(|(i, b)| cube(&b.id, true, of(i))).collect(),
            )
        })
        .collect();
    MassPropertiesResult { bodies, parts }
}
