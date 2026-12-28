//! Drawing sketches: one per view and one per sheet, the part
//! sketcher's own [`SketchState`], solved by the same solver. A view's is
//! in the view frame in model millimetres (y up), so it moves, rescales
//! and re-aligns with its view and its dimensions are true model sizes; a
//! sheet's is in sheet millimetres with y up. The model's edges a sketch
//! relates to are its externals, each held by a drawing reference so it
//! follows the model. This module lays them out for the canvas and the
//! exports: geometry in the Sketch line style (construction in the
//! Construction style, printed as that style says), driving dimensions in
//! the drawing's dimension style.

use crate::geom::ViewXform;
use crate::geom::{self, P2};
use crate::model::{Anchor, SheetId, TextAlign, TextPlace, Tolerance, ViewId};
use cad_protocol::methods::drawing::Curve2;
use cad_protocol::sketch::{Geometry, SketchState};
use serde::{Deserialize, Serialize};

/// A view's or a sheet's sketch: the solver's state and, for each of its
/// externals (ids -3, -4, ... in order), the drawing reference to the
/// model element it projects.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DrawingSketch {
    pub state: SketchState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub externals: Vec<Anchor>,
    /// How each dimension reads on paper, by constraint id: what a view
    /// dimension's panel sets. The solver never sees it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub looks: std::collections::BTreeMap<u32, DimLook>,
}

/// A sketch dimension's presentation in a drawing, as a view dimension
/// has it ([`crate::model::Dimension`]); what it measures and its value
/// are the sketch's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DimLook {
    /// Its text's template (`{{dim}}`); empty: the drawing's for its kind.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default)]
    pub tolerance: Tolerance,
    /// Unset: the standard's (ISO along the line, ANSI horizontal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    #[serde(default)]
    pub place: TextPlace,
    #[serde(default)]
    pub arrows_out: bool,
    #[serde(default)]
    pub far_side: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precision: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// A radius read as a diameter (or a diameter as a radius): unset,
    /// as the sketch holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter: Option<bool>,
    /// An angle's reflex side.
    #[serde(default)]
    pub reflex: bool,
}

impl DrawingSketch {
    pub fn is_empty(&self) -> bool {
        self.state.geometry.is_empty() && self.state.constraints.is_empty()
    }

    /// Takes a newer solved state, each look staying with its dimension:
    /// ids are list positions that deletions renumber,
    /// and a deletion keeps the rest in order, so the old list is walked
    /// against the new one, alike by kind, driving and label.
    pub fn set_state(&mut self, state: SketchState) {
        if !self.looks.is_empty() && state.constraints.len() < self.state.constraints.len() {
            let alike = |a: &cad_protocol::sketch::Constraint,
                         b: &cad_protocol::sketch::Constraint| {
                a.kind == b.kind && a.driving == b.driving && a.label == b.label
            };
            let mut looks = std::collections::BTreeMap::new();
            let mut j = 0;
            for old in &self.state.constraints {
                let Some(new) = state.constraints.get(j) else {
                    break;
                };
                if !alike(old, new) {
                    continue;
                }
                if let Some(l) = self.looks.get(&old.id.0) {
                    looks.insert(new.id.0, l.clone());
                }
                j += 1;
            }
            self.looks = looks;
        }
        self.state = state;
    }
}

impl DimLook {
    /// A sketch dimension of `kind` with this look, as a view dimension
    /// reads (`align` the standard's): what the layout draws and the panel
    /// edits. `None` for a constraint that is no dimension.
    pub fn dimension(
        &self,
        kind: cad_protocol::sketch::ConstraintKind,
        align: TextAlign,
    ) -> Option<crate::model::Dimension> {
        use crate::model::{DimKind, Measure};
        use cad_protocol::sketch::ConstraintKind as K;
        let round = |diameter: bool| match self.diameter.unwrap_or(diameter) {
            true => DimKind::Diameter,
            false => DimKind::Radius,
        };
        let kind = match kind {
            K::Distance => DimKind::Linear {
                measure: Measure::Aligned,
            },
            K::DistanceX => DimKind::Linear {
                measure: Measure::Horizontal,
            },
            K::DistanceY => DimKind::Linear {
                measure: Measure::Vertical,
            },
            K::Radius => round(false),
            K::Diameter => round(true),
            K::Angle => DimKind::Angle {
                reflex: self.reflex,
                sides: None,
            },
            _ => return None,
        };
        Some(crate::model::Dimension {
            kind,
            anchors: Vec::new(),
            text_at: [0.0, 0.0],
            centred: false,
            beyond: None,
            text: self.text.clone(),
            tolerance: self.tolerance,
            align: self.align.unwrap_or(align),
            place: self.place,
            arrows_out: self.arrows_out,
            value_override: None,
            far_side: self.far_side,
            precision: self.precision,
            style: self.style.clone(),
        })
    }
}

/// Whose sketch: a view's or a sheet's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "of", content = "id")]
pub enum SketchOf {
    View(ViewId),
    Sheet(SheetId),
}

/// A sheet sketch's coordinates on its sheet: y flipped to point up, so
/// Horizontal and Vertical mean what they do everywhere else.
pub const SHEET_XFORM: ViewXform = ViewXform {
    origin: [0.0, 0.0],
    scale: 1.0,
    turn: 0.0,
};

/// A sketch curve as the drawing's curves (B-splines as the curve itself,
/// not their poles).
pub fn curve(g: &Geometry) -> Option<Curve2> {
    Some(match g {
        Geometry::Point { .. } => return None,
        // an offset's round absorbed into a corner
        _ if g.is_dot() => return None,
        Geometry::Line { start, end } => Curve2::Line {
            start: *start,
            end: *end,
        },
        Geometry::Circle { center, radius } => Curve2::Circle {
            center: *center,
            radius: *radius,
        },
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => Curve2::Arc {
            center: *center,
            radius: *radius,
            start: *start_angle,
            end: *end_angle,
        },
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => Curve2::Ellipse {
            center: *center,
            major: *major_radius,
            minor: *minor_radius,
            rotation: *angle,
        },
        // a piece of an ellipse as points (paper takes them as they come)
        Geometry::EllipticalArc { .. } => Curve2::Polyline {
            points: cad_sketch::ellipse::points(g, std::f64::consts::TAU / 360.0),
        },
        Geometry::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        } => Curve2::Polyline {
            points: bspline_points(poles, weights, knots, multiplicities, *degree, *periodic),
        },
    })
}

/// Points along a (rational) B-spline, by de Boor's algorithm: enough for
/// paper, 24 a span.
pub fn bspline_points(
    poles: &[P2],
    weights: &[f64],
    knots: &[f64],
    multiplicities: &[u32],
    degree: u32,
    periodic: bool,
) -> Vec<P2> {
    let p = degree as usize;
    // a closed (periodic) one draws as its closed control polygon until
    // its knots are unwrapped here
    if periodic {
        let mut pts = poles.to_vec();
        pts.extend(poles.first().copied());
        return pts;
    }
    let cps: Vec<P2> = poles.to_vec();
    let ws: Vec<f64> = if weights.len() == poles.len() {
        weights.to_vec()
    } else {
        vec![1.0; poles.len()]
    };
    let flat: Vec<f64> = knots
        .iter()
        .zip(multiplicities)
        .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
        .collect();
    let n = cps.len();
    if n < 2 || p == 0 || flat.len() < n + p + 1 {
        return cps;
    }
    let (lo, hi) = (flat[p], flat[n]);
    let span_count = flat[p..=n]
        .windows(2)
        .filter(|w| w[1] > w[0])
        .count()
        .max(1);
    let steps = span_count * 24;
    (0..=steps)
        .map(|i| {
            let t = lo + (hi - lo) * i as f64 / steps as f64;
            de_boor(&cps, &ws, &flat, p, t.min(hi - 1e-12).max(lo))
        })
        .collect()
}

fn de_boor(cps: &[P2], ws: &[f64], knots: &[f64], p: usize, t: f64) -> P2 {
    let n = cps.len();
    let mut k = p;
    while k + 1 < n && t >= knots[k + 1] {
        k += 1;
    }
    let mut d: Vec<[f64; 3]> = (0..=p)
        .map(|j| {
            let i = j + k - p;
            let w = ws[i];
            [cps[i][0] * w, cps[i][1] * w, w]
        })
        .collect();
    for r in 1..=p {
        for j in (r..=p).rev() {
            let i = j + k - p;
            let den = knots[i + p + 1 - r] - knots[i];
            let a = if den.abs() < 1e-14 {
                0.0
            } else {
                (t - knots[i]) / den
            };
            let prev = d[j - 1];
            for (c, v) in d[j].iter_mut().enumerate() {
                *v = (1.0 - a) * prev[c] + a * *v;
            }
        }
    }
    let w = if d[p][2].abs() < 1e-14 { 1.0 } else { d[p][2] };
    [d[p][0] / w, d[p][1] / w]
}

/// A sketch point on the sheet.
pub fn to_sheet(x: &ViewXform, p: P2) -> P2 {
    x.to_sheet(p)
}

/// A sheet point in a sketch's coordinates.
pub fn to_sketch(x: &ViewXform, p: P2) -> P2 {
    x.to_view(p)
}

/// A direction in a sketch as one on the sheet (unit).
pub fn dir_to_sheet(x: &ViewXform, d: P2) -> P2 {
    geom::norm(geom::sub(x.to_sheet(d), x.to_sheet([0.0, 0.0])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clamped_cubic_runs_from_its_first_pole_to_its_last() {
        let poles = [[0.0, 0.0], [10.0, 10.0], [20.0, -10.0], [30.0, 0.0]];
        let pts = bspline_points(&poles, &[], &[0.0, 1.0], &[4, 4], 3, false);
        assert!(geom::dist(pts[0], poles[0]) < 1e-9);
        assert!(geom::dist(*pts.last().unwrap(), poles[3]) < 1e-9);
        // a Bézier's middle: (p0 + 3 p1 + 3 p2 + p3) / 8
        let mid = pts[pts.len() / 2];
        assert!(geom::dist(mid, [15.0, 0.0]) < 1e-9, "{mid:?}");
    }

    #[test]
    fn a_sheet_sketch_is_y_up() {
        assert_eq!(to_sheet(&SHEET_XFORM, [10.0, 5.0]), [10.0, -5.0]);
        assert_eq!(to_sketch(&SHEET_XFORM, [10.0, 20.0]), [10.0, -20.0]);
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;
    use cad_protocol::sketch::{Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef};

    fn dim(id: u32, kind: ConstraintKind, value: f64) -> Constraint {
        Constraint {
            id: ConstraintId(id),
            kind,
            first: GeoRef {
                geo: GeoId(0),
                pos: Default::default(),
            },
            second: None,
            third: None,
            value: Some(value),
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        }
    }

    #[test]
    fn a_deletion_renumbers_the_looks_with_their_dimensions() {
        use ConstraintKind::{Distance, Radius};
        let mut sk = DrawingSketch::default();
        sk.state.constraints = vec![
            dim(0, Distance, 10.0),
            dim(1, Radius, 5.0),
            dim(2, Distance, 7.0),
        ];
        let look = |t: &str| DimLook {
            text: t.into(),
            ..Default::default()
        };
        sk.looks.insert(1, look("R"));
        sk.looks.insert(2, look("L"));
        // the first is deleted: the rest move up one
        let mut next = sk.state.clone();
        next.constraints = vec![dim(0, Radius, 5.0), dim(1, Distance, 7.0)];
        sk.set_state(next);
        assert_eq!(sk.looks.get(&0), Some(&look("R")));
        assert_eq!(sk.looks.get(&1), Some(&look("L")));
        assert_eq!(sk.looks.len(), 2);
    }
}

/// A group of a sheet sketch's curves that moves as one when its sheet
/// changes paper: curves held together by relations or touching (a title
/// block drawn with lines alone is one), its box in sheet millimetres, y
/// down from the top-left corner, and how far it moves (y down).
#[derive(Clone, Debug, PartialEq)]
pub struct CornerGroup {
    pub min: P2,
    pub max: P2,
    pub shift: P2,
    geos: Vec<i32>,
}

impl CornerGroup {
    /// Whether `p` (y down) lies in the group's box.
    pub fn holds(&self, p: P2) -> bool {
        let e = 0.5;
        p[0] >= self.min[0] - e
            && p[0] <= self.max[0] + e
            && p[1] >= self.min[1] - e
            && p[1] <= self.max[1] + e
    }

    fn area(&self) -> f64 {
        (self.max[0] - self.min[0]) * (self.max[1] - self.min[1])
    }
}

/// The groups of a sheet sketch's curves and where each goes on a sheet
/// `dw` wider and `dh` taller than `old`: each keeps to the corner its
/// middle is nearest, so a title block in the bottom right stays there,
/// every relation and dimension inside a group as it was. A group held to
/// the sketch's origin or axes, or to the model, stays where it is.
pub fn corner_groups(state: &SketchState, old: P2, dw: f64, dh: f64) -> Vec<CornerGroup> {
    use std::collections::BTreeMap;
    let ids: Vec<i32> = state.geometry.iter().map(|g| g.id.0).collect();
    let mut parent: BTreeMap<i32, i32> = ids.iter().map(|i| (*i, *i)).collect();
    fn root(p: &mut BTreeMap<i32, i32>, mut i: i32) -> i32 {
        while p[&i] != i {
            let up = p[&p[&i]];
            p.insert(i, up);
            i = up;
        }
        i
    }
    fn join(p: &mut BTreeMap<i32, i32>, a: i32, b: i32) {
        let (a, b) = (root(p, a), root(p, b));
        if a != b {
            p.insert(a, b);
        }
    }
    let mut pinned: Vec<i32> = Vec::new();
    for c in &state.constraints {
        let refs: Vec<i32> = [Some(&c.first), c.second.as_ref(), c.third.as_ref()]
            .into_iter()
            .flatten()
            .map(|r| r.geo.0)
            .collect();
        let mine: Vec<i32> = refs
            .iter()
            .copied()
            .filter(|g| parent.contains_key(g))
            .collect();
        if mine.len() < refs.len() {
            pinned.extend(mine.iter().copied());
        }
        for w in mine.windows(2) {
            join(&mut parent, w[0], w[1]);
        }
    }
    // curves that touch, end to end or an end on a line (a cell's divider
    // ending on the block's frame), are one group with no relation saying so
    let live: Vec<&cad_protocol::sketch::GeometryItem> =
        state.geometry.iter().filter(|g| !g.construction).collect();
    for (i, a) in live.iter().enumerate() {
        for b in &live[i + 1..] {
            if touch(&a.geometry, &b.geometry) {
                join(&mut parent, a.id.0, b.id.0);
            }
        }
    }
    let pinned_roots: Vec<i32> = pinned.iter().map(|g| root(&mut parent, *g)).collect();
    let mut groups: BTreeMap<i32, CornerGroup> = BTreeMap::new();
    for g in &state.geometry {
        let r = root(&mut parent, g.id.0);
        for p in points_of(&g.geometry) {
            let q = [p[0], -p[1]];
            let e = groups.entry(r).or_insert(CornerGroup {
                min: q,
                max: q,
                shift: [0.0, 0.0],
                geos: Vec::new(),
            });
            e.min = [e.min[0].min(q[0]), e.min[1].min(q[1])];
            e.max = [e.max[0].max(q[0]), e.max[1].max(q[1])];
        }
        if let Some(e) = groups.get_mut(&r) {
            e.geos.push(g.id.0);
        }
    }
    for (r, g) in &mut groups {
        if pinned_roots.contains(r) {
            continue;
        }
        let mid = [(g.min[0] + g.max[0]) / 2.0, (g.min[1] + g.max[1]) / 2.0];
        g.shift = [
            if mid[0] > old[0] / 2.0 { dw } else { 0.0 },
            if mid[1] > old[1] / 2.0 { dh } else { 0.0 },
        ];
    }
    groups.into_values().collect()
}

/// How far a point of the sheet (y down) moves with the sketch: as the
/// smallest group whose box holds it, else none (it is not inside the
/// sketch's lines).
pub fn shift_with(groups: &[CornerGroup], p: P2) -> Option<P2> {
    groups
        .iter()
        .filter(|g| g.holds(p) && g.max != g.min)
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .map(|g| g.shift)
}

/// A sheet sketch's curves moved for a sheet `dw` wider and `dh` taller
/// than `old` ([`corner_groups`]). The sketch is in sheet millimetres, y
/// up, from the top-left corner.
pub fn keep_to_corners(state: &mut SketchState, old: P2, dw: f64, dh: f64) {
    let groups = corner_groups(state, old, dw, dh);
    move_groups(state, &groups);
}

/// Moves each group's curves by its shift.
pub fn move_groups(state: &mut SketchState, groups: &[CornerGroup]) {
    for grp in groups {
        if grp.shift == [0.0, 0.0] {
            continue;
        }
        for g in state
            .geometry
            .iter_mut()
            .filter(|g| grp.geos.contains(&g.id.0))
        {
            move_by(&mut g.geometry, grp.shift[0], -grp.shift[1]);
        }
    }
}

/// Whether two curves touch: an end of one on an end of the other or on a
/// line of the other.
fn touch(a: &Geometry, b: &Geometry) -> bool {
    const TOL: f64 = 0.01;
    let near = |p: P2, q: P2| geom::len(geom::sub(p, q)) <= TOL;
    let on = |p: P2, g: &Geometry| match g {
        Geometry::Line { start, end } => {
            let d = geom::sub(*end, *start);
            let l2 = geom::dot(d, d);
            if l2 <= 0.0 {
                return near(p, *start);
            }
            let t = (geom::dot(geom::sub(p, *start), d) / l2).clamp(0.0, 1.0);
            near(p, geom::add(*start, geom::mul(d, t)))
        }
        _ => ends_of(g).into_iter().any(|q| near(p, q)),
    };
    ends_of(a).into_iter().any(|p| on(p, b)) || ends_of(b).into_iter().any(|p| on(p, a))
}

/// A curve's ends: none for a closed one.
fn ends_of(g: &Geometry) -> Vec<P2> {
    match g {
        Geometry::Line { start, end } => vec![*start, *end],
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => [*start_angle, *end_angle]
            .iter()
            .map(|a| [center[0] + radius * a.cos(), center[1] + radius * a.sin()])
            .collect(),
        Geometry::BSpline { poles, .. } => poles
            .first()
            .into_iter()
            .chain(poles.last())
            .copied()
            .collect(),
        Geometry::Point { at } => vec![*at],
        _ => Vec::new(),
    }
}

fn points_of(g: &Geometry) -> Vec<crate::geom::P2> {
    match g {
        Geometry::Point { at } => vec![*at],
        Geometry::Line { start, end } => vec![*start, *end],
        Geometry::Circle { center, radius } | Geometry::Arc { center, radius, .. } => vec![
            [center[0] - radius, center[1] - radius],
            [center[0] + radius, center[1] + radius],
        ],
        Geometry::Ellipse { center, .. } | Geometry::EllipticalArc { center, .. } => vec![*center],
        Geometry::BSpline { poles, .. } => poles.clone(),
    }
}

fn move_by(g: &mut Geometry, dx: f64, dy: f64) {
    let m = |p: &mut crate::geom::P2| {
        p[0] += dx;
        p[1] += dy;
    };
    match g {
        Geometry::Point { at } => m(at),
        Geometry::Line { start, end } => {
            m(start);
            m(end);
        }
        Geometry::Circle { center, .. }
        | Geometry::Arc { center, .. }
        | Geometry::Ellipse { center, .. }
        | Geometry::EllipticalArc { center, .. } => m(center),
        Geometry::BSpline { poles, .. } => poles.iter_mut().for_each(m),
    }
}
