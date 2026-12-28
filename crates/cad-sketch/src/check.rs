//! Check Sketch, the checks on Exit Sketch
//! and Find Intersections: what in a sketch's profile a
//! feature would trip on, each finding with the place to show it and the
//! curves to light. The profile is the sketch's own curves that are not
//! construction (a spline's control points are not curves of it).
//!
//! Check Sketch for Feature names the same troubles: an open
//! contour (an end nothing meets), ends that almost meet (a gap), entities
//! on top of each other, a contour that crosses itself, more than two
//! entities at a point, and entities of no size.

use crate::edit;
use crate::geometry as g;
use crate::model::SketchModel;
use cad_protocol::sketch::{GeoId, GeoRef, Geometry, Point2, PointPos};
use cad_words::sketch::check as words;
use std::cell::OnceCell;
use std::f64::consts::TAU;

/// Ends closer than this (mm) meet; a point this close to a curve is on
/// it. Solved coincident ends are well within it.
pub const MEET: f64 = 1e-5;

/// What is wrong at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Problem {
    /// A curve of no size: a line of no length, an arc or circle of no
    /// radius, an arc of no sweep.
    ZeroLength,
    /// Two curves lie on each other for a stretch (one drawn twice, or
    /// overlapping).
    Overlap,
    /// Two ends almost meet but do not: a gap in the profile.
    Gap,
    /// An end nothing meets: the profile is open there.
    OpenEnd,
    /// Two curves cross away from their ends: the profile crosses itself.
    Crossing,
    /// More than two curves meet at a point (or one ends on another).
    Branch,
}

impl Problem {
    /// `n` of it, as a summary says them ("2 open ends"): the language
    /// chooses the word for the count.
    pub fn counted(self, n: usize) -> cad_words::Text {
        match self {
            Problem::ZeroLength => words::count_curves_of_no_size(n),
            Problem::Overlap => words::count_overlaps(n),
            Problem::Gap => words::count_gaps(n),
            Problem::OpenEnd => words::count_open_ends(n),
            Problem::Crossing => words::count_self_intersections(n),
            Problem::Branch => words::count_branches(n),
        }
    }

    /// What it is, by the place it marks.
    pub fn tag(self) -> &'static str {
        match self {
            Problem::ZeroLength => words::NO_SIZE.text(),
            Problem::Overlap => words::OVERLAP.text(),
            Problem::Gap => words::GAP.text(),
            Problem::OpenEnd => words::OPEN_END.text(),
            Problem::Crossing => words::CROSSING.text(),
            Problem::Branch => words::BRANCH.text(),
        }
    }
}

/// One thing wrong: what, where to mark it, and the curves to light.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub problem: Problem,
    pub at: Point2,
    pub curves: Vec<GeoId>,
    /// A gap's width (mm).
    pub size: Option<f64>,
}

/// The sketch's profile: its own curves, not construction, not points,
/// not a spline's control points.
fn profile(model: &SketchModel) -> Vec<(GeoId, &Geometry)> {
    model
        .state
        .geometry
        .iter()
        .filter(|i| i.id.0 >= 0 && !i.construction && !model.is_internal(i.id))
        .filter(|i| !matches!(i.geometry, Geometry::Point { .. }))
        .map(|i| (i.id, &i.geometry))
        .collect()
}

/// Where the sketch's profile curves lie on each other ([`Problem::Overlap`]:
/// one drawn twice, or along part of another), each pair once, as [`check`]
/// finds them but without its other findings. Asked of every sketch each time
/// the engine says what state it is in, so curves are paired
/// only where their boxes meet, sorted along x: a sketch of many thousands of
/// curves takes a few milliseconds.
pub fn overlaps(model: &SketchModel) -> Vec<Finding> {
    let mut curves: Vec<(GeoId, &Geometry, [Point2; 2])> = model
        .state
        .geometry
        .iter()
        .filter(|i| i.id.0 >= 0 && !i.construction && !model.is_internal(i.id))
        .filter(|i| !matches!(i.geometry, Geometry::Point { .. }) && !of_no_size(&i.geometry))
        .filter_map(|i| {
            let b = crate::model::bounds_of(std::iter::once(i))?;
            Some((i.id, &i.geometry, b))
        })
        .collect();
    curves.sort_by(|a, b| a.2[0][0].total_cmp(&b.2[0][0]));
    let mut out = vec![];
    for (k, (ga, a, ba)) in curves.iter().enumerate() {
        for (gb, b, bb) in &curves[k + 1..] {
            if bb[0][0] > ba[1][0] + MEET {
                break;
            }
            if bb[0][1] > ba[1][1] + MEET || bb[1][1] < ba[0][1] - MEET {
                continue;
            }
            if let Some(at) = overlap(a, b) {
                out.push(Finding {
                    problem: Problem::Overlap,
                    at,
                    curves: vec![*ga, *gb],
                    size: None,
                });
            }
        }
    }
    out
}

/// A curve's two ends, when it has them (a circle, an ellipse and a
/// closed spline have none).
fn ends(geometry: &Geometry) -> Option<[Point2; 2]> {
    if matches!(geometry, Geometry::BSpline { periodic: true, .. }) {
        return None;
    }
    let a = g::point_of(geometry, PointPos::Start)?;
    let b = g::point_of(geometry, PointPos::End)?;
    // a spline drawn round to its start is closed too
    (matches!(
        geometry,
        Geometry::Line { .. } | Geometry::Arc { .. } | Geometry::EllipticalArc { .. }
    ) || g::distance(a, b) > MEET)
        .then_some([a, b])
}

fn is_end(geometry: &Geometry, p: Point2) -> bool {
    ends(geometry).is_some_and(|e| e.iter().any(|q| g::distance(*q, p) < MEET))
}

fn of_no_size(geometry: &Geometry) -> bool {
    if g::degenerate(geometry).is_some() {
        return true;
    }
    match geometry {
        Geometry::Arc {
            start_angle,
            end_angle,
            ..
        } => (end_angle - start_angle).abs() < 1e-9,
        Geometry::Ellipse {
            major_radius,
            minor_radius,
            ..
        } => major_radius.abs() < g::DEGENERATE || minor_radius.abs() < g::DEGENERATE,
        Geometry::EllipticalArc {
            major_radius,
            minor_radius,
            start_angle,
            end_angle,
            ..
        } => {
            major_radius.abs() < g::DEGENERATE
                || minor_radius.abs() < g::DEGENERATE
                || (end_angle - start_angle).abs() < 1e-9
        }
        _ => false,
    }
}

/// Where two curves lie on each other for a stretch: the middle of it.
fn overlap(a: &Geometry, b: &Geometry) -> Option<Point2> {
    match (a, b) {
        (Geometry::Line { start: a0, end: a1 }, Geometry::Line { start: b0, end: b1 }) => {
            let d = g::sub(*a1, *a0);
            let len = g::length(d);
            if len < g::DEGENERATE {
                return None;
            }
            let u = g::scale(d, 1.0 / len);
            // both of b's ends on a's line
            let off = |p: Point2| g::cross(u, g::sub(p, *a0)).abs();
            if off(*b0) > MEET || off(*b1) > MEET {
                return None;
            }
            let t = |p: Point2| g::dot(u, g::sub(p, *a0));
            let (s0, s1) = (t(*b0).min(t(*b1)), t(*b0).max(t(*b1)));
            let (lo, hi) = (s0.max(0.0), s1.min(len));
            (hi - lo > MEET).then(|| g::add(*a0, g::scale(u, (lo + hi) * 0.5)))
        }
        _ => {
            let round = |x: &Geometry| match *x {
                Geometry::Circle { center, radius } => Some((center, radius, 0.0, TAU)),
                Geometry::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                } => Some((center, radius, start_angle, end_angle)),
                _ => None,
            };
            if let (Some((ca, ra, sa, ea)), Some((cb, rb, sb, eb))) = (round(a), round(b)) {
                if g::distance(ca, cb) > MEET || (ra - rb).abs() > MEET {
                    return None;
                }
                let mid = arcs_overlap((sa, ea), (sb, eb))?;
                return Some(g::add(ca, [ra * mid.cos(), ra * mid.sin()]));
            }
            // splines and ellipses: only one drawn twice
            g::same_curve(a, b, MEET).then(|| {
                g::point_of(a, PointPos::Start)
                    .or_else(|| g::point_of(a, PointPos::Mid))
                    .unwrap_or([0.0, 0.0])
            })
        }
    }
}

/// The middle angle of where two counter-clockwise angle ranges overlap
/// for more than a sliver, if they do.
fn arcs_overlap(a: (f64, f64), b: (f64, f64)) -> Option<f64> {
    let norm = |x: f64| x.rem_euclid(TAU);
    let sweep = |(s, e): (f64, f64)| {
        let w = e - s;
        if w >= TAU - 1e-12 { TAU } else { norm(w) }
    };
    let (wa, wb) = (sweep(a), sweep(b));
    // b's range measured from a's start, tried as it is and one turn on
    let sb = norm(b.0 - a.0);
    let mut best: Option<(f64, f64)> = None;
    for shift in [sb - TAU, sb, sb + TAU] {
        let lo = shift.max(0.0);
        let hi = (shift + wb).min(wa);
        if hi - lo > 1e-7 && best.is_none_or(|(l, h)| hi - lo > h - l) {
            best = Some((lo, hi));
        }
    }
    best.map(|(lo, hi)| a.0 + (lo + hi) * 0.5)
}

/// A curve as pieces the crossing maths takes exactly: lines, arcs and
/// circles as they are, a spline or an ellipse as a fine polyline.
fn pieces(geometry: &Geometry) -> Vec<Geometry> {
    match geometry {
        Geometry::Line { .. } | Geometry::Arc { .. } | Geometry::Circle { .. } => {
            vec![geometry.clone()]
        }
        Geometry::BSpline { .. } => polyline(&crate::spline::points(geometry)),
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            polyline(&crate::ellipse::points(geometry, TAU / 96.0))
        }
        Geometry::Point { .. } => vec![],
    }
}

fn polyline(points: &[Point2]) -> Vec<Geometry> {
    points
        .windows(2)
        .filter(|w| g::distance(w[0], w[1]) > g::DEGENERATE)
        .map(|w| Geometry::Line {
            start: w[0],
            end: w[1],
        })
        .collect()
}

/// A curve as the checks pair it with others: a box it lies in, and its
/// pieces, worked out the first time it is near another. A sketch of
/// lettering is hundreds of splines, and each sampled again for every other
/// held the window seconds as the sketch closed.
struct Near<'a> {
    geo: GeoId,
    curve: &'a Geometry,
    lies_in: [Point2; 2],
    pieces: OnceCell<Vec<(Geometry, [Point2; 2])>>,
}

impl<'a> Near<'a> {
    fn new(geo: GeoId, curve: &'a Geometry) -> Self {
        Near {
            geo,
            curve,
            lies_in: lies_in(curve),
            pieces: OnceCell::new(),
        }
    }

    fn pieces(&self) -> &[(Geometry, [Point2; 2])] {
        self.pieces.get_or_init(|| {
            let boxed = |p: Geometry| {
                let b = lies_in(&p);
                (p, b)
            };
            pieces(self.curve).into_iter().map(boxed).collect()
        })
    }
}

/// A box `curve` lies in; one with none, everywhere.
fn lies_in(curve: &Geometry) -> [Point2; 2] {
    edit::bounds(curve).unwrap_or([[f64::NEG_INFINITY; 2], [f64::INFINITY; 2]])
}

/// Whether what lies in one box can come within [`MEET`] of what lies in the
/// other.
fn boxes_meet(a: &[Point2; 2], b: &[Point2; 2]) -> bool {
    (0..2).all(|k| a[0][k] <= b[1][k] + MEET && b[0][k] <= a[1][k] + MEET)
}

/// The pairs of `curves`, by index, whose boxes meet, the lesser first, in
/// order: the rest neither touch, cross nor lie on each other.
fn pairs(curves: &[Near<'_>]) -> Vec<(usize, usize)> {
    let mut by_x: Vec<usize> = (0..curves.len()).collect();
    by_x.sort_by(|a, b| curves[*a].lies_in[0][0].total_cmp(&curves[*b].lies_in[0][0]));
    let mut out = vec![];
    for (k, i) in by_x.iter().enumerate() {
        let a = &curves[*i].lies_in;
        for j in &by_x[k + 1..] {
            let b = &curves[*j].lies_in;
            if b[0][0] > a[1][0] + MEET {
                break;
            }
            if boxes_meet(a, b) {
                out.push(((*i).min(*j), (*i).max(*j)));
            }
        }
    }
    out.sort_unstable();
    out
}

/// Where two curves cross or touch (each point once).
fn crossings_of(a: &Near<'_>, b: &Near<'_>) -> Vec<Point2> {
    let mut out: Vec<Point2> = vec![];
    for (pa, ba) in a.pieces() {
        if !boxes_meet(ba, &b.lies_in) {
            continue;
        }
        for (pb, bb) in b.pieces() {
            if !boxes_meet(ba, bb) {
                continue;
            }
            for p in edit::crossings(pa, pb) {
                if !out.iter().any(|q| g::distance(*q, p) < MEET * 10.0) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Checks a sketch's profile. `near` (mm, the view's pick distance) is how
/// close two ends that do not meet must be to count as a gap rather than
/// two open ends.
pub fn check(model: &SketchModel, near: f64) -> Vec<Finding> {
    found(model, near, true)
}

/// [`check`], its `crossings` left out where nobody asks for them: the
/// branches they find go too.
fn found(model: &SketchModel, near: f64, crossings: bool) -> Vec<Finding> {
    let curves = profile(model);
    let mut out: Vec<Finding> = vec![];
    let finding = |problem, at, curves: Vec<GeoId>| Finding {
        problem,
        at,
        curves,
        size: None,
    };

    for (geo, c) in &curves {
        if of_no_size(c) {
            let at = g::point_of(c, PointPos::Start)
                .or_else(|| g::point_of(c, PointPos::Mid))
                .unwrap_or([0.0, 0.0]);
            out.push(finding(Problem::ZeroLength, at, vec![*geo]));
        }
    }
    let sized: Vec<Near<'_>> = curves
        .iter()
        .filter(|(_, c)| !of_no_size(c))
        .map(|(geo, c)| Near::new(*geo, c))
        .collect();
    let pairs = pairs(&sized);
    // each curve's, by index: what an end of it can lie on
    let mut beside: Vec<Vec<usize>> = vec![vec![]; sized.len()];
    // the pairs that do not lie on each other
    let mut apart: Vec<(usize, usize)> = vec![];
    for (i, j) in pairs {
        beside[i].push(j);
        beside[j].push(i);
        let (a, b) = (&sized[i], &sized[j]);
        match overlap(a.curve, b.curve) {
            Some(at) => out.push(finding(Problem::Overlap, at, vec![a.geo, b.geo])),
            None => apart.push((i, j)),
        }
    }

    // Ends: where each meets others' ends, lies on another curve, or
    // nearly meets one.
    let all_ends: Vec<(usize, PointPos, Point2)> = sized
        .iter()
        .enumerate()
        .filter_map(|(i, c)| ends(c.curve).map(|e| (i, e)))
        .flat_map(|(i, e)| [(i, PointPos::Start, e[0]), (i, PointPos::End, e[1])])
        .collect();
    let mut by_x: Vec<usize> = (0..all_ends.len()).collect();
    by_x.sort_by(|a, b| all_ends[*a].2[0].total_cmp(&all_ends[*b].2[0]));
    // the ends no more than `d` from `p` along x, in order
    let along_x = |p: Point2, d: f64| -> Vec<&(usize, PointPos, Point2)> {
        let from = by_x.partition_point(|k| all_ends[*k].2[0] < p[0] - d);
        let mut at: Vec<usize> = by_x[from..]
            .iter()
            .copied()
            .take_while(|k| all_ends[*k].2[0] <= p[0] + d)
            .collect();
        at.sort_unstable();
        at.into_iter().map(|k| &all_ends[k]).collect()
    };
    let mut gaps: Vec<(GeoRef, GeoRef)> = vec![];
    let mut branches: Vec<Point2> = vec![];
    for (i, pos, p) in &all_ends {
        let geo = &sized[*i].geo;
        let meeting: Vec<GeoId> = along_x(*p, MEET)
            .into_iter()
            .filter(|(o, op, q)| (o, op) != (i, pos) && g::distance(*p, *q) < MEET)
            .map(|(o, ..)| sized[*o].geo)
            .collect();
        let on_another = beside[*i].iter().map(|o| &sized[*o]).any(|o| {
            boxes_meet(&[*p, *p], &o.lies_in)
                && !is_end(o.curve, *p)
                && g::distance_to_curve(*p, o.curve) < MEET
        });
        if meeting.len() >= 2 && !branches.iter().any(|b| g::distance(*b, *p) < MEET) {
            branches.push(*p);
            let mut at_point = vec![*geo];
            at_point.extend(meeting.iter().copied());
            at_point.dedup();
            out.push(finding(Problem::Branch, *p, at_point));
        }
        if !meeting.is_empty() || on_another {
            continue;
        }
        // nothing meets it: a gap if another end is near, else open
        let me = GeoRef {
            geo: *geo,
            pos: *pos,
        };
        let close = along_x(*p, near)
            .into_iter()
            .filter(|(o, op, _)| (o, op) != (i, pos))
            .map(|(o, op, q)| {
                let other = GeoRef {
                    geo: sized[*o].geo,
                    pos: *op,
                };
                (other, *q, g::distance(*p, *q))
            })
            .filter(|(_, _, d)| *d < near)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        match close {
            Some((other, q, d)) => {
                if !gaps
                    .iter()
                    .any(|(a, b)| (*a, *b) == (other, me) || (*a, *b) == (me, other))
                {
                    gaps.push((me, other));
                    out.push(Finding {
                        problem: Problem::Gap,
                        at: g::midpoint(*p, q),
                        curves: vec![*geo, other.geo],
                        size: Some(d),
                    });
                }
            }
            None => out.push(finding(Problem::OpenEnd, *p, vec![*geo])),
        }
    }

    // Crossings away from the ends; an end on another curve's middle is a
    // branch (a T).
    for (i, j) in apart.into_iter().filter(|_| crossings) {
        let (a, b) = (&sized[i], &sized[j]);
        for p in crossings_of(a, b) {
            let problem = match (is_end(a.curve, p), is_end(b.curve, p)) {
                (true, true) => continue,
                (false, false) => Problem::Crossing,
                _ => Problem::Branch,
            };
            if problem == Problem::Branch && branches.iter().any(|q| g::distance(*q, p) < MEET) {
                continue;
            }
            if problem == Problem::Branch {
                branches.push(p);
            }
            out.push(finding(problem, p, vec![a.geo, b.geo]));
        }
    }
    out.sort_by_key(|f| f.problem);
    out
}

/// What Exit Sketch stops for: what is a slip whatever
/// the sketch is for: a curve of no size, a curve drawn twice, ends that
/// almost meet. Open ends, crossings, branches and curves sharing only a
/// stretch are Check Sketch's to report: a sketch of open curves is what
/// Boundary, Fill and a loft's guides take, and overlapping and crossing
/// outlines make the regions Extrude picks from.
pub fn on_exit(model: &SketchModel, near: f64) -> Vec<Finding> {
    let twice = |f: &Finding| match f.curves.as_slice() {
        [a, b] => model
            .geometry(*a)
            .zip(model.geometry(*b))
            .is_some_and(|(a, b)| g::same_curve(&a.geometry, &b.geometry, MEET)),
        _ => false,
    };
    found(model, near, false)
        .into_iter()
        .filter(|f| match f.problem {
            Problem::ZeroLength | Problem::Gap => true,
            Problem::Overlap => twice(f),
            _ => false,
        })
        .collect()
}

/// "2 open ends · 1 gap", in the order of `Problem`; empty for none.
pub fn summary(findings: &[Finding]) -> cad_words::Text {
    let mut problems: Vec<Problem> = findings.iter().map(|f| f.problem).collect();
    problems.sort();
    problems.dedup();
    let counted = problems.into_iter().map(|p| {
        let n = findings.iter().filter(|f| f.problem == p).count();
        p.counted(n)
    });
    counted.reduce(words::first_then).unwrap_or_default()
}

/// What a feature will make of its input, said before the engine is
/// asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Caution {
    pub text: cad_words::Text,
    /// It builds all the same (open curves left out); `false`: it makes
    /// nothing, so nothing is asked of the engine.
    pub builds: bool,
}

/// What extruding the whole sketch as a solid will make of it, said
/// before the engine is asked, or `None` when its
/// outline is closed and clean. `regions`: how many closed regions it
/// has (`regions::Regions`; with more than one the tool asks for the
/// ones to extrude instead). An open outline makes no solid; open curves
/// beside a closed one are left out of it; a curve of no size or curves
/// lying on each other can stop it building.
pub fn extrude_caution(
    model: &SketchModel,
    regions: usize,
    near: f64,
    units: cad_core::units::Units,
) -> Option<Caution> {
    let text = caution_text(model, regions, near, units)?;
    Some(Caution {
        text,
        builds: regions > 0,
    })
}

fn caution_text(
    model: &SketchModel,
    regions: usize,
    near: f64,
    units: cad_core::units::Units,
) -> Option<cad_words::Text> {
    let found = check(model, near);
    let count = |p: Problem| found.iter().filter(|f| f.problem == p).count();
    let gap = found
        .iter()
        .filter(|f| f.problem == Problem::Gap)
        .filter_map(|f| f.size)
        .max_by(f64::total_cmp);
    let open = count(Problem::OpenEnd);
    if regions == 0 && all_construction(model) {
        return Some(words::NO_SOLID_ITS_LINES_ARE_ALL.into());
    }
    if regions == 0 {
        let why = match gap {
            Some(g) => {
                words::a_gap_of_units_keeps_its(units.show(g, cad_core::units::Quantity::Length))
            }
            None if open > 0 => words::its_outline_is_open_ends(Problem::OpenEnd.counted(open)),
            None => words::IT_HAS_NO_CLOSED_OUTLINE.into(),
        };
        return Some(words::no_solid_why_close_it_in(why));
    }
    if count(Problem::ZeroLength) > 0 {
        return Some(words::IT_HAS_A_CURVE_OF_NO.into());
    }
    if count(Problem::Overlap) > 0 {
        return Some(words::CURVES_OF_IT_LIE_ON_EACH.into());
    }
    let loose = open + 2 * count(Problem::Gap);
    (loose > 0).then(|| words::its_open_curves_ends_are(Problem::OpenEnd.counted(loose)))
}

/// Whether it has curves and every one is construction, as those Project
/// Geometry makes are: closed or not, they outline nothing.
fn all_construction(model: &SketchModel) -> bool {
    let mut curves = (model.state.geometry.iter())
        .filter(|g| !matches!(g.geometry, Geometry::Point { .. }) && !model.is_internal(g.id))
        .peekable();
    curves.peek().is_some() && curves.all(|g| g.construction)
}

/// A point where two curves cross, for Find Intersections.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub at: Point2,
    pub a: GeoId,
    pub b: GeoId,
}

/// Where curves cross or touch (Find Intersections): among
/// `among` and every other curve (the sketch's own, construction too, and
/// the model's it holds), or among all of them when `among` is empty.
/// Places where a point of the sketch already is (two curves joined end
/// to end, a curve's end on another) are left out: there is nothing to
/// find there.
pub fn intersections(model: &SketchModel, among: &[GeoId]) -> Vec<Crossing> {
    let curves: Vec<Near<'_>> = model
        .state
        .geometry
        .iter()
        .chain(model.state.external.iter())
        .filter(|i| !model.is_internal(i.id) && !matches!(i.geometry, Geometry::Point { .. }))
        .filter(|i| !of_no_size(&i.geometry))
        .map(|i| Near::new(i.id, &i.geometry))
        .collect();
    let wanted = |a: GeoId, b: GeoId| among.is_empty() || among.contains(&a) || among.contains(&b);
    let existing: Vec<Point2> = model
        .state
        .geometry
        .iter()
        .flat_map(|i| match &i.geometry {
            Geometry::Point { at } => vec![*at],
            c => ends(c).map(Vec::from).unwrap_or_default(),
        })
        .collect();
    let mut out: Vec<Crossing> = vec![];
    for (i, j) in pairs(&curves) {
        let (a, b) = (&curves[i], &curves[j]);
        if !wanted(a.geo, b.geo) || overlap(a.curve, b.curve).is_some() {
            continue;
        }
        for p in crossings_of(a, b) {
            if existing.iter().any(|q| g::distance(*q, p) < MEET) {
                continue;
            }
            if out.iter().any(|c| g::distance(c.at, p) < MEET) {
                continue;
            }
            out.push(Crossing {
                at: p,
                a: a.geo,
                b: b.geo,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, SketchState};

    fn item(id: i32, geometry: Geometry) -> GeometryItem {
        GeometryItem {
            id: GeoId(id),
            geometry,
            construction: false,
        }
    }
    fn line(id: i32, start: Point2, end: Point2) -> GeometryItem {
        item(id, Geometry::Line { start, end })
    }
    fn model(geometry: Vec<GeometryItem>) -> SketchModel {
        SketchModel::new(SketchState {
            geometry,
            ..Default::default()
        })
    }
    fn problems(f: &[Finding]) -> Vec<Problem> {
        f.iter().map(|f| f.problem).collect()
    }

    /// What an extrude of the whole sketch will make of it.
    #[test]
    fn an_extrude_says_what_the_sketch_makes() {
        let rect = || {
            vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [10.0, 0.0], [10.0, 5.0]),
                line(2, [10.0, 5.0], [0.0, 5.0]),
                line(3, [0.0, 5.0], [0.0, 0.0]),
            ]
        };
        assert_eq!(
            extrude_caution(&model(rect()), 1, 0.5, cad_core::units::Units::MM),
            None
        );
        // open: no solid, nothing to build
        let mut open = rect();
        open.pop();
        let c = extrude_caution(&model(open), 0, 0.5, cad_core::units::Units::MM).unwrap();
        assert!(!c.builds);
        let said = c.text;
        assert!(
            said.starts_with("No solid: its outline is open (2 open ends)"),
            "{said}"
        );
        assert!(said.contains("surface (U)"));
        // a gap: said with its width
        let mut gap = rect();
        gap[3] = line(3, [0.0, 5.0], [0.0, 0.1]);
        let said = extrude_caution(&model(gap), 0, 0.5, cad_core::units::Units::MM)
            .unwrap()
            .text;
        assert!(said.contains("a gap of 0.1 mm"), "{said}");
        // a line beside the closed outline: left out
        let mut tail = rect();
        tail.push(line(4, [20.0, 0.0], [30.0, 0.0]));
        let c = extrude_caution(&model(tail), 1, 0.5, cad_core::units::Units::MM).unwrap();
        assert!(c.builds, "the closed outline builds");
        assert_eq!(
            c.text,
            "Open curves (2 open ends) are ignored. Only the closed outline is used."
        );
        // a side drawn twice
        let mut twice = rect();
        twice.push(line(4, [0.0, 0.0], [10.0, 0.0]));
        assert!(
            extrude_caution(&model(twice), 1, 0.5, cad_core::units::Units::MM)
                .unwrap()
                .text
                .contains("overlap")
        );
    }

    /// The overlaps the engine flags on a sketch are those
    /// the whole check finds, each pair once, construction left out.
    #[test]
    fn overlaps_are_the_checks_overlaps() {
        let mut g = vec![
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(1, [10.0, 0.0], [10.0, 5.0]),
            line(2, [10.0, 5.0], [0.0, 5.0]),
            line(3, [0.0, 5.0], [0.0, 0.0]),
            // the bottom drawn twice, the right side along half of it
            line(4, [10.0, 0.0], [0.0, 0.0]),
            line(5, [10.0, 2.0], [10.0, 4.0]),
            // apart, and a construction copy of the top
            line(6, [40.0, 0.0], [50.0, 0.0]),
        ];
        let mut copy = line(7, [0.0, 5.0], [10.0, 5.0]);
        copy.construction = true;
        g.push(copy);
        let m = model(g);
        let pairs = |f: Vec<Finding>| {
            let mut p: Vec<Vec<GeoId>> = f
                .into_iter()
                .filter(|f| f.problem == Problem::Overlap)
                .map(|f| {
                    let mut c = f.curves;
                    c.sort();
                    c
                })
                .collect();
            p.sort();
            p
        };
        let found = pairs(overlaps(&m));
        assert_eq!(
            found,
            vec![vec![GeoId(0), GeoId(4)], vec![GeoId(1), GeoId(5)]]
        );
        assert_eq!(found, pairs(check(&m, 0.5)));
    }

    #[test]
    fn a_closed_rectangle_is_clean() {
        let m = model(vec![
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(1, [10.0, 0.0], [10.0, 5.0]),
            line(2, [10.0, 5.0], [0.0, 5.0]),
            line(3, [0.0, 5.0], [0.0, 0.0]),
            item(
                4,
                Geometry::Circle {
                    center: [5.0, 2.5],
                    radius: 1.0,
                },
            ),
        ]);
        assert_eq!(check(&m, 0.5), vec![]);
        assert_eq!(summary(&[]), "");
    }

    #[test]
    fn open_ends_gaps_overlaps_crossings_and_no_size() {
        let m = model(vec![
            // an L, open at both ends
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(1, [10.0, 0.0], [10.0, 10.0]),
            // a gap of 0.2 to the L's start
            line(2, [-0.2, 0.0], [-0.2, -8.0]),
            // on top of part of the L's first side
            line(3, [4.0, 0.0], [6.0, 0.0]),
            // a cross: two lines crossing in their middles
            line(4, [20.0, -5.0], [30.0, 5.0]),
            line(5, [20.0, 5.0], [30.0, -5.0]),
            // a line of no length
            line(6, [50.0, 50.0], [50.0, 50.0]),
        ]);
        let f = check(&m, 0.5);
        let p = problems(&f);
        assert!(p.contains(&Problem::ZeroLength), "{p:?}");
        assert!(p.contains(&Problem::Overlap), "{p:?}");
        let gap = f.iter().find(|f| f.problem == Problem::Gap).unwrap();
        assert!((gap.size.unwrap() - 0.2).abs() < 1e-9);
        assert_eq!(
            f.iter().filter(|f| f.problem == Problem::Crossing).count(),
            1
        );
        assert!(p.contains(&Problem::OpenEnd));
        let s = summary(&f);
        assert!(
            s.contains("1 overlap") && s.contains("1 gap") && s.contains("self-intersection"),
            "{s}"
        );
    }

    #[test]
    fn a_line_across_a_rectangle_branches_but_exit_lets_it_be() {
        let m = model(vec![
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(1, [10.0, 0.0], [10.0, 5.0]),
            line(2, [10.0, 5.0], [0.0, 5.0]),
            line(3, [0.0, 5.0], [0.0, 0.0]),
            // ends on both sides: regions, on purpose
            line(4, [5.0, 0.0], [5.0, 5.0]),
        ]);
        let f = check(&m, 0.5);
        assert_eq!(problems(&f), [Problem::Branch, Problem::Branch]);
        assert!(on_exit(&m, 0.5).is_empty());
        // an open path is not a slip either; a gap is
        let path = model(vec![
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(1, [10.0, 0.0], [20.0, 5.0]),
        ]);
        assert_eq!(
            problems(&check(&path, 0.5)),
            [Problem::OpenEnd, Problem::OpenEnd]
        );
        assert!(on_exit(&path, 0.5).is_empty());
        let gap = model(vec![
            line(0, [0.0, 0.0], [10.0, 0.0]),
            line(1, [10.1, 0.0], [20.0, 5.0]),
        ]);
        assert_eq!(problems(&on_exit(&gap, 0.5)), [Problem::Gap]);
        // two outlines sharing a stretch of side: regions, not a slip; a
        // line drawn twice is
        let shared = model(vec![
            line(0, [0.0, 0.0], [20.0, 0.0]),
            line(1, [10.0, 0.0], [30.0, 0.0]),
        ]);
        assert!(problems(&check(&shared, 0.5)).contains(&Problem::Overlap));
        assert!(on_exit(&shared, 0.5).is_empty());
        let twice = model(vec![
            line(0, [0.0, 0.0], [20.0, 0.0]),
            line(1, [20.0, 0.0], [0.0, 0.0]),
        ]);
        assert_eq!(problems(&on_exit(&twice, 0.5)), [Problem::Overlap]);
    }

    /// A sketch of lettering closes at once: curves are checked only
    /// against those near them. 120 letters took 39 s; a tenth of a second is
    /// a click's whole budget, and this is some 10 ms.
    #[test]
    fn a_sketch_of_lettering_closes_at_once() {
        let bow = |x: f64, y: f64, up: f64| Geometry::BSpline {
            poles: vec![[x, y], [x, y + up], [x + 2.0, y + up], [x + 2.0, y]],
            weights: vec![1.0; 4],
            knots: vec![0.0, 1.0],
            multiplicities: vec![4, 4],
            degree: 3,
            periodic: false,
        };
        // a round letter: an outline and the hole in it, two curves each
        let letter = |l: i32| {
            let x = 3.0 * f64::from(l);
            [
                bow(x, 0.0, 2.0),
                bow(x, 0.0, -2.0),
                bow(x, 0.0, 1.0),
                bow(x, 0.0, -1.0),
            ]
        };
        let curves = (0..300).flat_map(letter);
        let m = model(curves.zip(0..).map(|(g, id)| item(id, g)).collect());
        let started = std::time::Instant::now();
        assert!(on_exit(&m, 0.1).is_empty());
        assert!(
            started.elapsed().as_millis() < 100,
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn arcs_on_the_same_circle_overlap_only_where_they_share_angles() {
        assert!(arcs_overlap((0.0, 1.0), (0.5, 2.0)).is_some());
        assert!(arcs_overlap((0.0, 1.0), (1.0, 2.0)).is_none(), "end to end");
        assert!(
            arcs_overlap((6.0, 7.0), (0.0, 0.5)).is_some(),
            "across zero"
        );
        assert!(arcs_overlap((0.0, TAU), (3.0, 4.0)).is_some(), "a circle");
    }

    #[test]
    fn intersections_leave_out_joints_and_take_the_model() {
        let mut state = SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [10.0, 0.0], [10.0, 10.0]),
                line(2, [5.0, -5.0], [5.0, 5.0]),
            ],
            ..Default::default()
        };
        state.external.push(GeometryItem {
            id: GeoId(-3),
            geometry: Geometry::Circle {
                center: [10.0, 5.0],
                radius: 2.0,
            },
            construction: true,
        });
        let m = SketchModel::new(state);
        let all = intersections(&m, &[]);
        // 2 crosses 0 at (5, 0); the circle crosses 1 twice
        assert_eq!(all.len(), 3, "{all:?}");
        let of_2 = intersections(&m, &[GeoId(2)]);
        assert_eq!(of_2.len(), 1);
        assert!(g::distance(of_2[0].at, [5.0, 0.0]) < 1e-9);
    }
}
