//! A flat pattern as a DXF to cut from: 1:1 in millimetres,
//! LINE, ARC and CIRCLE only, so what a laser or a press brake's software reads is true
//! geometry. Not through the drawing's DXF, which writes at paper scale and flattens curves
//! for paper. R12 for the reason that one is: every CAM package reads it and it needs no
//! handles.
//!
//! The outline and every hole go on CUT, each bend's line on BEND_UP where it folds
//! towards whoever reads the file and BEND_DOWN where it folds away. Lines and arcs of the
//! flat stay what they are, a side running past a bend one line. A curve crossing a bend
//! is read by its points and fitted with arcs within [`FIT`], which is inside the 0.01 mm
//! a flat is held to.

use super::unfold::Flat;
use super::{cross, dot, norm, scaled, sub, unit};
use cad_occt::OcctError;
use cad_words::features::sheet_dxf as words;
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::fmt::Write as _;

/// How far a fitted arc may stray from the curve it stands for, mm.
pub const FIT: f64 = 0.005;

/// Between flats laid side by side in one file, mm.
const SIDE_BY_SIDE: f64 = 10.0;

/// The layers of a flat's file.
pub const CUT: &str = "CUT";
pub const BEND_UP: &str = "BEND_UP";
pub const BEND_DOWN: &str = "BEND_DOWN";
/// For what is marked and not cut: nothing yet, there so a shop's setup can name it.
pub const MARK: &str = "MARK";

/// One entity in the file, in the file's own millimetres.
#[derive(Clone, Debug, PartialEq)]
pub enum Entity {
    Line {
        layer: &'static str,
        a: [f64; 2],
        b: [f64; 2],
    },
    /// Anticlockwise from `from` to `to`, degrees, as DXF has it.
    Arc {
        layer: &'static str,
        centre: [f64; 2],
        radius: f64,
        from: f64,
        to: f64,
    },
    Circle {
        layer: &'static str,
        centre: [f64; 2],
        radius: f64,
    },
}

impl Entity {
    /// Where it starts and ends; a circle does neither.
    fn ends(&self) -> Option<[[f64; 2]; 2]> {
        match self {
            Entity::Line { a, b, .. } => Some([*a, *b]),
            Entity::Arc {
                centre,
                radius,
                from,
                to,
                ..
            } => Some([from, to].map(|deg| {
                let a = deg.to_radians();
                [centre[0] + radius * a.cos(), centre[1] + radius * a.sin()]
            })),
            Entity::Circle { .. } => None,
        }
    }

    fn moved(&mut self, by: [f64; 2]) {
        let shift = |p: &mut [f64; 2]| {
            p[0] += by[0];
            p[1] += by[1];
        };
        match self {
            Entity::Line { a, b, .. } => {
                shift(a);
                shift(b);
            }
            Entity::Arc { centre, .. } | Entity::Circle { centre, .. } => shift(centre),
        }
    }

    /// The box round it, for laying flats out.
    pub(super) fn extent(&self) -> ([f64; 2], [f64; 2]) {
        match self {
            Entity::Line { a, b, .. } => (
                [a[0].min(b[0]), a[1].min(b[1])],
                [a[0].max(b[0]), a[1].max(b[1])],
            ),
            Entity::Circle { centre, radius, .. } => (
                [centre[0] - radius, centre[1] - radius],
                [centre[0] + radius, centre[1] + radius],
            ),
            Entity::Arc {
                centre,
                radius,
                from,
                to,
                ..
            } => {
                let at = |deg: f64| {
                    let r = deg.to_radians();
                    [centre[0] + radius * r.cos(), centre[1] + radius * r.sin()]
                };
                let mut points = vec![at(*from), at(*to)];
                let sweep = (to - from).rem_euclid(360.0);
                for quarter in [0.0, 90.0, 180.0, 270.0] {
                    if (quarter - from).rem_euclid(360.0) <= sweep {
                        points.push(at(quarter));
                    }
                }
                let mut lo = points[0];
                let mut hi = points[0];
                for p in &points {
                    lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                    hi = [hi[0].max(p[0]), hi[1].max(p[1])];
                }
                (lo, hi)
            }
        }
    }
}

/// The flat's plane as the file's X and Y: X along its longest straight side, so a part
/// comes out square to the sheet it is nested on, and seen from the positive side of the
/// model, so it is the part as the view shows it and not its mirror image. Whether that
/// is the side the flat is laid out from says which bends come towards whoever reads it.
fn axes(flat: &Flat, outline: &[u32]) -> ([f64; 3], [f64; 3], bool) {
    let t = &flat.shape.topology;
    // a side is every straight edge along one line: the flat's faces split at its bends
    // cut a long side into pieces, a piece for each panel and bend
    let mut sides: Vec<([f64; 3], [f64; 3], f64)> = vec![];
    for &e in outline {
        let info = &t.edges[e as usize - 1];
        let Some(d) = unit(info.direction).filter(|_| info.curve == 0) else {
            continue;
        };
        let across = |p: [f64; 3]| sub(p, scaled(d, dot(p, d)));
        let off = across(info.start);
        match sides
            .iter_mut()
            .find(|(w, o, _)| dot(*w, d).abs() > 1.0 - 1e-9 && norm(sub(across(*o), off)) < 1e-6)
        {
            Some(side) => side.2 += info.length,
            None => sides.push((d, off, info.length)),
        }
    }
    let longest: Option<(f64, [f64; 3])> = sides
        .into_iter()
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(d, _, l)| (l, d));
    let n = flat.normal;
    let fallback = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let mut u = longest
        .and_then(|(_, d)| unit(d))
        .unwrap_or_else(|| unit(cross(fallback, n)).unwrap_or([1.0, 0.0, 0.0]));
    let biggest = |d: [f64; 3]| {
        (0..3)
            .max_by(|a, b| d[*a].abs().total_cmp(&d[*b].abs()))
            .map_or(0.0, |k| d[k])
    };
    // the same way however its edge happens to run
    if biggest(u) < 0.0 {
        u = [-u[0], -u[1], -u[2]];
    }
    let from_laid_side = biggest(n) >= 0.0;
    let towards = if from_laid_side {
        n
    } else {
        [-n[0], -n[1], -n[2]]
    };
    (u, cross(towards, u), from_laid_side)
}

/// A fitted piece of a curve.
enum Fitted {
    Line,
    Arc { centre: [f64; 2], radius: f64 },
}

/// The circle through three points, if they do not lie on a line.
fn circle_through(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<([f64; 2], f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-12 {
        return None;
    }
    let sq = |p: [f64; 2]| p[0] * p[0] + p[1] * p[1];
    let x = (sq(a) * (b[1] - c[1]) + sq(b) * (c[1] - a[1]) + sq(c) * (a[1] - b[1])) / d;
    let y = (sq(a) * (c[0] - b[0]) + sq(b) * (a[0] - c[0]) + sq(c) * (b[0] - a[0])) / d;
    let r = (a[0] - x).hypot(a[1] - y);
    Some(([x, y], r))
}

/// What fits `points` within [`FIT`]: a line, or an arc through both ends and the middle,
/// of less than half a turn. None if neither does.
fn fit(points: &[[f64; 2]]) -> Option<Fitted> {
    let (a, b) = (points[0], *points.last()?);
    let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
    let off_line = |p: &[f64; 2]| {
        if chord < 1e-12 {
            (p[0] - a[0]).hypot(p[1] - a[1])
        } else {
            ((p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])).abs() / chord
        }
    };
    if points.iter().all(|p| off_line(p) <= FIT) {
        return Some(Fitted::Line);
    }
    let (centre, radius) = circle_through(a, points[points.len() / 2], b)?;
    if chord < 1e-9
        || points
            .iter()
            .any(|p| ((p[0] - centre[0]).hypot(p[1] - centre[1]) - radius).abs() > FIT)
    {
        return None;
    }
    // a run of points on one side of the chord, under half a turn
    let side = |p: &[f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let way = side(&points[points.len() / 2]).signum();
    if side(&centre).signum() == way {
        return None;
    }
    Some(Fitted::Arc { centre, radius })
}

/// An arc on `layer` from `a` to `b` round `centre`, by way of `via`.
fn arc_between(
    layer: &'static str,
    centre: [f64; 2],
    radius: f64,
    a: [f64; 2],
    via: [f64; 2],
    b: [f64; 2],
) -> Entity {
    let angle = |p: [f64; 2]| (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let (start, mid, end) = (angle(a), angle(via), angle(b));
    let anticlockwise = (mid - start).rem_euclid(TAU) <= (end - start).rem_euclid(TAU);
    let (from, to) = if anticlockwise {
        (start, end)
    } else {
        (end, start)
    };
    Entity::Arc {
        layer,
        centre,
        radius,
        from: from.to_degrees().rem_euclid(360.0),
        to: to.to_degrees().rem_euclid(360.0),
    }
}

/// `points` along a curve as lines and arcs within [`FIT`], each piece as long as fits.
fn fitted_curve(points: &[[f64; 2]]) -> Vec<Entity> {
    let mut out = vec![];
    let mut i = 0;
    while i + 1 < points.len() {
        // the furthest it reaches: doubling, then halving back
        let last = points.len() - 1;
        let (mut good, mut step) = (i + 1, 2usize);
        while good + step <= last && fit(&points[i..=good + step]).is_some() {
            good += step;
            step *= 2;
        }
        while step >= 1 {
            if good + step <= last && fit(&points[i..=good + step]).is_some() {
                good += step;
            }
            step /= 2;
        }
        let run = &points[i..=good];
        out.push(match fit(run) {
            Some(Fitted::Arc { centre, radius }) => arc_between(
                CUT,
                centre,
                radius,
                run[0],
                run[run.len() / 2],
                points[good],
            ),
            _ => Entity::Line {
                layer: CUT,
                a: points[i],
                b: points[good],
            },
        });
        i = good;
    }
    out
}

/// Arcs that make up a whole circle, as one: what a shop's software reads as a hole.
#[cfg(test)]
fn whole_circles(entities: Vec<Entity>) -> Vec<Entity> {
    let none = vec![vec![]; entities.len()];
    whole_circles_of(entities, none).0
}

/// [`whole_circles`], each entity with what it is of (the flat's edges), a circle of all
/// its arcs'.
fn whole_circles_of(entities: Vec<Entity>, of: Vec<Vec<u32>>) -> (Vec<Entity>, Vec<Vec<u32>>) {
    let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let mut used = vec![false; entities.len()];
    let mut out = vec![];
    let mut out_of = vec![];
    for (i, e) in entities.iter().enumerate() {
        let Entity::Arc {
            layer,
            centre,
            radius,
            ..
        } = e
        else {
            continue;
        };
        if used[i] {
            continue;
        }
        let of_it: Vec<usize> = entities
            .iter()
            .enumerate()
            .filter(|(k, o)| {
                !used[*k]
                    && matches!(o, Entity::Arc { centre: c, radius: r, .. }
                        if same(c[0], centre[0]) && same(c[1], centre[1]) && same(*r, *radius))
            })
            .map(|(k, _)| k)
            .collect();
        let swept: f64 = of_it
            .iter()
            .map(|k| match &entities[*k] {
                Entity::Arc { from, to, .. } => (to - from).rem_euclid(360.0),
                _ => 0.0,
            })
            .sum();
        if of_it.len() > 1 && same(swept, 360.0) {
            let mut edges = vec![];
            for k in of_it {
                used[k] = true;
                edges.extend(of[k].iter().copied());
            }
            edges.sort_unstable();
            edges.dedup();
            out.push(Entity::Circle {
                layer,
                centre: *centre,
                radius: *radius,
            });
            out_of.push(edges);
        }
    }
    for (i, (e, o)) in entities.into_iter().zip(of).enumerate() {
        if !used[i] {
            out.push(e);
            out_of.push(o);
        }
    }
    (out, out_of)
}

/// What goes in the file of one flat, its low corner at the origin.
/// What one edge of a flat comes to on the `CUT` layer, `flat2` placing it.
pub(super) fn entities_of_edge(
    shape: &cad_topo::NamedShape,
    e: u32,
    flat2: &impl Fn([f64; 3]) -> [f64; 2],
) -> Result<Vec<Entity>, OcctError> {
    let info = &shape.topology.edges[e as usize - 1];
    let (a, b) = (flat2(info.start), flat2(info.end));
    Ok(match info.curve {
        0 => vec![Entity::Line { layer: CUT, a, b }],
        1 => {
            let centre = flat2(info.location);
            let closed = norm(sub(info.start, info.end)) < 1e-9;
            if closed || info.length >= TAU * info.radius - 1e-6 {
                vec![Entity::Circle {
                    layer: CUT,
                    centre,
                    radius: info.radius,
                }]
            } else {
                vec![arc_between(
                    CUT,
                    centre,
                    info.radius,
                    a,
                    flat2(info.middle),
                    b,
                )]
            }
        }
        // a curve crossing a bend: by its points, about one each half millimetre
        _ => {
            let count = ((info.length / 0.5).ceil() as u32).clamp(33, 2001);
            let points: Vec<[f64; 2]> = shape
                .shape
                .edge_points(e, count)?
                .into_iter()
                .map(flat2)
                .collect();
            fitted_curve(&points)
        }
    })
}

/// A flat as its file and a drawing lay it out, in the file's millimetres: what is cut
/// (the outline and every hole, on [`CUT`]) and each bend's line, the low corner of
/// what is cut at the origin.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatLayout {
    pub cut: Vec<Entity>,
    pub bends: Vec<LaidBend>,
    /// For each of `cut`, the folded body's edges that lie along it (1-based), longest
    /// first: what a drawing's dimension to that line lasts by. A
    /// line several folded edges lie along (a flange's side running on across its bend)
    /// is named by each; one a curve crossing a bend was fitted into, by that curve's.
    pub cut_edges: Vec<Vec<u32>>,
    /// The corners of what is cut (where its lines and arcs meet), each with the
    /// folded body's vertices there.
    pub corners: Vec<LaidCorner>,
}

/// A corner of a flat, where two of the lines or arcs it is cut along meet.
#[derive(Clone, Debug, PartialEq)]
pub struct LaidCorner {
    pub at: [f64; 2],
    /// The folded body's vertices that land there (1-based).
    pub vertices: Vec<u32>,
}

/// How near a folded edge laid flat comes to the flat's line it is: the 0.01 mm a flat
/// is held to, past what fitting a curve across a bend strays.
const ON: f64 = 0.01;

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far `p` is from an entity of the file.
fn distance_to(e: &Entity, p: [f64; 2]) -> f64 {
    match *e {
        Entity::Line { a, b, .. } => {
            let d = [b[0] - a[0], b[1] - a[1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let t = if l2 < 1e-24 {
                0.0
            } else {
                (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
            };
            dist(p, [a[0] + d[0] * t, a[1] + d[1] * t])
        }
        Entity::Circle { centre, radius, .. } => (dist(p, centre) - radius).abs(),
        Entity::Arc {
            centre,
            radius,
            from,
            to,
            ..
        } => {
            let at = (p[1] - centre[1]).atan2(p[0] - centre[0]).to_degrees();
            if (at - from).rem_euclid(360.0) <= (to - from).rem_euclid(360.0) + 1e-9 {
                (dist(p, centre) - radius).abs()
            } else {
                let end = |deg: f64| {
                    let r = deg.to_radians();
                    [centre[0] + radius * r.cos(), centre[1] + radius * r.sin()]
                };
                dist(p, end(from)).min(dist(p, end(to)))
            }
        }
    }
}

/// An entity's ends; a circle has none.
fn ends_of(e: &Entity) -> Option<[[f64; 2]; 2]> {
    match *e {
        Entity::Line { a, b, .. } => Some([a, b]),
        Entity::Arc {
            centre,
            radius,
            from,
            to,
            ..
        } => {
            let end = |deg: f64| {
                let r = deg.to_radians();
                [centre[0] + radius * r.cos(), centre[1] + radius * r.sin()]
            };
            Some([end(from), end(to)])
        }
        Entity::Circle { .. } => None,
    }
}

/// Each of `cut`'s folded edges and the flat's corners with their folded vertices
/// (`FlatLayout::cut_edges`, `corners`): `of` says which of the flat's own edges each
/// entity is of, `place` lays a point of the flat's place out as the file has it.
fn named(
    cut: &[Entity],
    of: &[Vec<u32>],
    laid: &[super::unfold::LaidEdge],
    place: &impl Fn([f64; 3]) -> [f64; 2],
) -> (Vec<Vec<u32>>, Vec<LaidCorner>) {
    // which of the flat's edges each folded edge landed on, by its middle
    let mut on_flat_edge: std::collections::HashMap<u32, Vec<&super::unfold::LaidEdge>> =
        std::collections::HashMap::new();
    for l in laid {
        let m = place(l.middle);
        let nearest = cut
            .iter()
            .enumerate()
            .map(|(i, e)| (i, distance_to(e, m)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, d)) = nearest
            && d <= ON
        {
            for &f in &of[i] {
                on_flat_edge.entry(f).or_default().push(l);
            }
        }
    }
    let cut_edges = of
        .iter()
        .map(|flat_edges| {
            let mut along: Vec<&super::unfold::LaidEdge> = flat_edges
                .iter()
                .flat_map(|f| on_flat_edge.get(f).into_iter().flatten().copied())
                .collect();
            along.sort_by(|a, b| b.length.total_cmp(&a.length).then(a.edge.cmp(&b.edge)));
            let mut edges: Vec<u32> = vec![];
            for l in along {
                if !edges.contains(&l.edge) {
                    edges.push(l.edge);
                }
            }
            edges
        })
        .collect();
    // the corners: ends where entities of different edges of the flat meet (a curve
    // fitted into several pieces joins its own pieces at no corner)
    let mut points: Vec<([f64; 2], Vec<usize>)> = vec![];
    for (i, e) in cut.iter().enumerate() {
        for p in ends_of(e).into_iter().flatten() {
            match points.iter_mut().find(|(q, _)| dist(*q, p) < 1e-6) {
                Some((_, at)) => at.push(i),
                None => points.push((p, vec![i])),
            }
        }
    }
    let corners = points
        .into_iter()
        .filter(|(_, at)| !(at.len() == 2 && at[0] != at[1] && of[at[0]] == of[at[1]]))
        .map(|(at, _)| {
            let mut vertices = vec![];
            for l in laid {
                for (end, v) in l.ends.iter().zip(l.vertices) {
                    if let Some(v) = v
                        && dist(place(*end), at) <= ON
                        && !vertices.contains(&v)
                    {
                        vertices.push(v);
                    }
                }
            }
            LaidCorner { at, vertices }
        })
        .collect();
    (cut_edges, corners)
}

/// One bend's line as the flat's file lays it out.
#[derive(Clone, Debug, PartialEq)]
pub struct LaidBend {
    /// Which of the flat's `bends`.
    pub index: usize,
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// It folds towards whoever reads the file (its layer [`BEND_UP`]).
    pub toward_reader: bool,
}

/// The flat laid out as its file has it ([`FlatLayout`]).
pub fn flat_layout(flat: &Flat) -> Result<FlatLayout, OcctError> {
    let t = &flat.shape.topology;
    let n = flat.normal;
    // its top, a face for each panel and bend: the outline is the edges
    // of one of them alone, a seam between two of them no cut
    let tops: Vec<u32> = (1..=t.faces.len() as u32)
        .filter(|f| {
            let info = &t.faces[*f as usize - 1];
            info.surface == 0 && dot(info.direction, n) > 1.0 - 1e-6
        })
        .collect();
    let Some(&top) = tops.first() else {
        return Err(OcctError::Failed(
            words::A_FLAT_WITH_NO_FACE_ON.text().to_owned(),
        ));
    };
    let mut outline: Vec<u32> = vec![];
    for &f in &tops {
        for &e in t.edges_of_face(f) {
            let on_tops = t
                .faces_of_edge(e)
                .iter()
                .filter(|g| tops.contains(g))
                .count();
            if on_tops == 1 && !t.edges[e as usize - 1].degenerated && !outline.contains(&e) {
                outline.push(e);
            }
        }
    }
    let (u, v, from_laid_side) = axes(flat, &outline);
    let origin = t.faces[top as usize - 1].location;
    let flat2 = |p: [f64; 3]| {
        let q = sub(p, origin);
        [dot(q, u), dot(q, v)]
    };
    let mut cut = vec![];
    let mut of = vec![];
    for &e in &outline {
        let made = entities_of_edge(&flat.shape, e, &flat2)?;
        of.extend(std::iter::repeat_n(vec![e], made.len()));
        cut.extend(made);
    }
    let (mut cut, of) = whole_circles_of(cut, of);
    // `up` is towards the side it is laid out from: towards the reader or not
    let mut bends: Vec<LaidBend> = flat
        .bends
        .iter()
        .enumerate()
        .map(|(index, b)| LaidBend {
            index,
            a: flat2(b.from),
            b: flat2(b.to),
            toward_reader: b.up == from_laid_side,
        })
        .collect();
    // the low corner of what is cut at the origin
    let mut lo = [f64::INFINITY; 2];
    for e in &cut {
        let (l, _) = e.extent();
        lo = [lo[0].min(l[0]), lo[1].min(l[1])];
    }
    if !lo[0].is_finite() {
        lo = [0.0, 0.0];
    }
    for e in &mut cut {
        e.moved([-lo[0], -lo[1]]);
    }
    for b in &mut bends {
        b.a = [b.a[0] - lo[0], b.a[1] - lo[1]];
        b.b = [b.b[0] - lo[0], b.b[1] - lo[1]];
    }
    let place = |p: [f64; 3]| {
        let q = flat2(p);
        [q[0] - lo[0], q[1] - lo[1]]
    };
    let (cut_edges, corners) = named(&cut, &of, &flat.laid, &place);
    Ok(FlatLayout {
        cut,
        bends,
        cut_edges,
        corners,
    })
}

/// Lines that go on straight made one: the flat has a face for each
/// panel and bend, so a side running past a bend comes in pieces, and a cutter slows
/// or pierces at every end its software does not join. Only where two lines alone meet,
/// one carrying the other on; the layout keeps them apart, each named by the folded
/// edge it came from.
fn joined_lines(all: Vec<Entity>) -> Vec<Entity> {
    // how far the point between two may lie off the one made of them, mm
    const STRAIGHT: f64 = 1e-6;
    let key = |p: [f64; 2]| [(p[0] * 1e5).round() as i64, (p[1] * 1e5).round() as i64];
    let mut met: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (i, e) in all.iter().enumerate() {
        for p in e.ends().into_iter().flatten() {
            met.entry(key(p)).or_default().push(i);
        }
    }
    let line = |i: usize| match &all[i] {
        Entity::Line { a, b, .. } => Some((*a, *b)),
        _ => None,
    };
    let mut taken = vec![false; all.len()];
    // what goes on straight from `to`, a line running there from `from`: its far end
    let on = |at: usize, from: [f64; 2], to: [f64; 2], taken: &mut Vec<bool>| {
        let [i, j] = met.get(&key(to))?[..] else {
            return None;
        };
        let next = if i == at { j } else { i };
        if next == at || taken[next] {
            return None;
        }
        let (a, b) = line(next)?;
        let far = if key(a) == key(to) { b } else { a };
        let (run, step) = (
            [to[0] - from[0], to[1] - from[1]],
            [far[0] - to[0], far[1] - to[1]],
        );
        let whole = [far[0] - from[0], far[1] - from[1]];
        let off = (whole[0] * run[1] - whole[1] * run[0]).abs() / whole[0].hypot(whole[1]);
        // (one back over the first is no way on, and may leave no length to divide by)
        let straight = run[0] * step[0] + run[1] * step[1] > 0.0 && off < STRAIGHT;
        straight.then(|| {
            taken[next] = true;
            (next, far)
        })
    };
    let mut out = Vec::with_capacity(all.len());
    for (i, e) in all.iter().enumerate() {
        if taken[i] {
            continue;
        }
        taken[i] = true;
        let Entity::Line { layer, a, b } = e else {
            out.push(e.clone());
            continue;
        };
        let (mut a, mut b) = (*a, *b);
        let mut last = i;
        while let Some((next, far)) = on(last, a, b, &mut taken) {
            (last, b) = (next, far);
        }
        last = i;
        while let Some((next, far)) = on(last, b, a, &mut taken) {
            (last, a) = (next, far);
        }
        out.push(Entity::Line { layer, a, b });
    }
    out
}

/// What goes in the flat's file: what is cut, then each bend's line on [`BEND_UP`]
/// where it folds towards whoever reads the file and [`BEND_DOWN`] where it folds
/// away.
pub fn flat_entities(flat: &Flat) -> Result<Vec<Entity>, OcctError> {
    let FlatLayout { cut, bends, .. } = flat_layout(flat)?;
    let mut cut = joined_lines(cut);
    cut.extend(bends.into_iter().map(|b| Entity::Line {
        layer: if b.toward_reader { BEND_UP } else { BEND_DOWN },
        a: b.a,
        b: b.b,
    }));
    Ok(cut)
}

/// A number as the file has it: a micrometre's a thousandth of what a shop can tell.
fn number(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// Flats side by side in one R12 file, millimetres, y up.
pub fn flats_dxf(flats: &[&Flat]) -> Result<String, OcctError> {
    let mut all: Vec<Entity> = vec![];
    let mut x = 0.0f64;
    for flat in flats {
        let mut these = flat_entities(flat)?;
        let mut width = 0.0f64;
        for e in &mut these {
            e.moved([x, 0.0]);
            width = width.max(e.extent().1[0]);
        }
        all.extend(these);
        x = width + SIDE_BY_SIDE;
    }
    let mut s = String::new();
    let mut pair = |code: u16, value: &str| {
        let _ = writeln!(s, "{code:>3}\n{value}");
    };
    pair(0, "SECTION");
    pair(2, "HEADER");
    pair(9, "$ACADVER");
    pair(1, "AC1009");
    // millimetres, as R12 can say it
    pair(9, "$MEASUREMENT");
    pair(70, "1");
    pair(0, "ENDSEC");
    pair(0, "SECTION");
    pair(2, "TABLES");
    pair(0, "TABLE");
    pair(2, "LTYPE");
    pair(70, "1");
    pair(0, "LTYPE");
    pair(2, "CONTINUOUS");
    pair(70, "0");
    pair(3, "Solid line");
    pair(72, "65");
    pair(73, "0");
    pair(40, "0.0");
    pair(0, "ENDTAB");
    pair(0, "TABLE");
    pair(2, "LAYER");
    pair(70, "4");
    for (name, colour) in [(CUT, "7"), (BEND_UP, "1"), (BEND_DOWN, "5"), (MARK, "3")] {
        pair(0, "LAYER");
        pair(2, name);
        pair(70, "0");
        pair(62, colour);
        pair(6, "CONTINUOUS");
    }
    pair(0, "ENDTAB");
    pair(0, "ENDSEC");
    pair(0, "SECTION");
    pair(2, "ENTITIES");
    for e in &all {
        match e {
            Entity::Line { layer, a, b } => {
                pair(0, "LINE");
                pair(8, layer);
                pair(10, &number(a[0]));
                pair(20, &number(a[1]));
                pair(30, "0");
                pair(11, &number(b[0]));
                pair(21, &number(b[1]));
                pair(31, "0");
            }
            Entity::Arc {
                layer,
                centre,
                radius,
                from,
                to,
            } => {
                pair(0, "ARC");
                pair(8, layer);
                pair(10, &number(centre[0]));
                pair(20, &number(centre[1]));
                pair(30, "0");
                pair(40, &number(*radius));
                pair(50, &number(*from));
                pair(51, &number(*to));
            }
            Entity::Circle {
                layer,
                centre,
                radius,
            } => {
                pair(0, "CIRCLE");
                pair(8, layer);
                pair(10, &number(centre[0]));
                pair(20, &number(centre[1]));
                pair(30, "0");
                pair(40, &number(*radius));
            }
        }
    }
    pair(0, "ENDSEC");
    pair(0, "EOF");
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A circular arc's points, as a curve crossing a bend comes.
    fn on_circle(c: [f64; 2], r: f64, from: f64, to: f64, n: usize) -> Vec<[f64; 2]> {
        (0..n)
            .map(|i| {
                let a = from + (to - from) * i as f64 / (n - 1) as f64;
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            })
            .collect()
    }

    #[test]
    fn points_on_a_line_come_to_one_line() {
        let points: Vec<[f64; 2]> = (0..33)
            .map(|i| [f64::from(i), 2.0 * f64::from(i)])
            .collect();
        let out = fitted_curve(&points);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(matches!(out[0], Entity::Line { .. }));
    }

    #[test]
    fn points_on_a_circle_come_to_its_arc() {
        let points = on_circle([3.0, -2.0], 12.0, 0.2, 1.4, 65);
        let out = fitted_curve(&points);
        assert_eq!(out.len(), 1, "{out:?}");
        let Entity::Arc {
            centre,
            radius,
            from,
            to,
            ..
        } = out[0]
        else {
            panic!("{out:?}");
        };
        assert!((centre[0] - 3.0).abs() < 1e-6 && (centre[1] + 2.0).abs() < 1e-6);
        assert!((radius - 12.0).abs() < 1e-6);
        assert!((from - 0.2f64.to_degrees()).abs() < 1e-6);
        assert!((to - 1.4f64.to_degrees()).abs() < 1e-6);
    }

    /// Run clockwise, an arc still says anticlockwise, as DXF has it.
    #[test]
    fn an_arc_run_clockwise_reads_anticlockwise() {
        let points = on_circle([0.0, 0.0], 10.0, 1.4, 0.2, 65);
        let out = fitted_curve(&points);
        let Entity::Arc { from, to, .. } = out[0] else {
            panic!("{out:?}");
        };
        assert!((from - 0.2f64.to_degrees()).abs() < 1e-6, "{from}");
        assert!((to - 1.4f64.to_degrees()).abs() < 1e-6, "{to}");
    }

    /// A curve no one arc fits: pieces, each within what it is held to, ends joined.
    #[test]
    fn a_curve_comes_to_arcs_within_the_fit() {
        let points: Vec<[f64; 2]> = (0..801)
            .map(|i| {
                let x = f64::from(i) * 0.25;
                [x, 20.0 * (x / 25.0).sin()]
            })
            .collect();
        let out = fitted_curve(&points);
        assert!(out.len() > 2, "more than one piece: {out:?}");
        let at = |deg: f64, c: [f64; 2], r: f64| {
            let a = deg.to_radians();
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        };
        for p in &points {
            let near = out
                .iter()
                .map(|e| match e {
                    Entity::Line { a, b, .. } => {
                        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                        let l = dx * dx + dy * dy;
                        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l).clamp(0.0, 1.0);
                        (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
                    }
                    Entity::Arc {
                        centre,
                        radius,
                        from,
                        to,
                        ..
                    } => {
                        let (s, f) = (at(*from, *centre, *radius), at(*to, *centre, *radius));
                        let angle = (p[1] - centre[1]).atan2(p[0] - centre[0]).to_degrees();
                        if (angle - from).rem_euclid(360.0) <= (to - from).rem_euclid(360.0) {
                            ((p[0] - centre[0]).hypot(p[1] - centre[1]) - radius).abs()
                        } else {
                            (p[0] - s[0])
                                .hypot(p[1] - s[1])
                                .min((p[0] - f[0]).hypot(p[1] - f[1]))
                        }
                    }
                    Entity::Circle { .. } => f64::MAX,
                })
                .fold(f64::MAX, f64::min);
            assert!(near <= FIT + 1e-9, "{p:?} is {near} from it");
        }
    }

    /// A side in pieces is one line, whichever way each runs, and stops at a
    /// corner, at a place more than two meet, and at an arc.
    #[test]
    fn a_side_past_its_bends_is_one_line() {
        let line = |a: [f64; 2], b: [f64; 2]| Entity::Line { layer: CUT, a, b };
        // a plate 120.786 x 60, its long sides cut at each bend's start and end
        let (h, w) = (60.0, 120.786);
        let mut pieces = vec![line([0.0, h], [0.0, 0.0]), line([w, h], [w, 0.0])];
        let stops = [0.0, 12.0, 15.393, 105.393, 108.786, w];
        for (i, s) in stops.windows(2).enumerate() {
            for y in [0.0, h] {
                let (a, b) = ([s[0], y], [s[1], y]);
                pieces.push(if i % 2 == 0 { line(a, b) } else { line(b, a) });
            }
        }
        // from the middle too: the piece first met has some on both sides
        pieces.rotate_left(6);
        let out = joined_lines(pieces);
        assert_eq!(out.len(), 4, "{out:?}");
        let length = |e: &Entity| {
            let [a, b] = e.ends().unwrap();
            (b[0] - a[0]).hypot(b[1] - a[1])
        };
        let mut long: Vec<f64> = out.iter().map(length).collect();
        long.sort_by(f64::total_cmp);
        assert_eq!(long, [h, h, w, w]);
        // an arc carrying on from a line is no line; three at a point stay three
        let quarter = Entity::Arc {
            layer: CUT,
            centre: [10.0, 5.0],
            radius: 5.0,
            from: 270.0,
            to: 0.0,
        };
        assert_eq!(
            joined_lines(vec![line([0.0, 0.0], [10.0, 0.0]), quarter]).len(),
            2
        );
        let star = vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([10.0, 0.0], [20.0, 0.0]),
            line([10.0, 0.0], [10.0, 9.0]),
        ];
        assert_eq!(joined_lines(star).len(), 3);
        // a corner of a hundredth of a degree is a corner
        let bent = vec![
            line([0.0, 0.0], [50.0, 0.0]),
            line([50.0, 0.0], [100.0, 0.0087]),
        ];
        assert_eq!(joined_lines(bent).len(), 2);
    }

    #[test]
    fn two_halves_of_a_circle_come_to_a_circle() {
        let half = |from: f64, to: f64| Entity::Arc {
            layer: CUT,
            centre: [5.0, 5.0],
            radius: 2.0,
            from,
            to,
        };
        let out = whole_circles(vec![half(0.0, 180.0), half(180.0, 0.0)]);
        assert_eq!(
            out,
            vec![Entity::Circle {
                layer: CUT,
                centre: [5.0, 5.0],
                radius: 2.0
            }]
        );
        // a quarter stays as it is
        let out = whole_circles(vec![half(0.0, 90.0)]);
        assert!(matches!(out[0], Entity::Arc { .. }));
    }
}
