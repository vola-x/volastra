//! What would come back wrong from the shop, said where it is: a flat
//! that overlaps itself, a hole too close to a bend, a flange shorter than a brake can
//! hold, a relief too small, a bend past what its table covers. Warnings only: nothing
//! here stops a build, and every limit is shown and can be typed
//! (`cad_core::sheet_metal::SheetLimits`).
//!
//! All of it is read off the outline as it lies flat, in the plane, exactly: lines and
//! arcs against each other in closed form. It is the outline and not the flat solid, as
//! a flat overlapping itself may make no solid, or one lying through itself that nothing
//! else would notice; and that is the one that most needs saying.

use super::dxf::{CUT, Entity, entities_of_edge};
use super::unfold::{FlatBend, FlatOutline, Unfold, bend_faces, flat_outline};
use super::{add, cross, dot, scaled, sub, unit};
use crate::Body;
use cad_core::sheet_metal::{BendRule, DEDUCTION_MAX_ANGLE, SheetLimits};
use cad_occt::Cancel;
use cad_words::features::sheet_checks as words;
use std::collections::HashMap;

/// Two ends this close are one joint: the accuracy edges are laid out to and more.
const JOINT: f64 = 1e-5;
/// How finely an arc is walked to measure from it, mm: well under what a panel shows.
const SAG: f64 = 2e-4;
/// How many places along a bend a flange is measured.
const SAMPLES: usize = 9;

/// Which check said so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FindingKind {
    Overlap,
    HoleNearBend,
    ShortFlange,
    SmallRelief,
    RadiusOffTable,
}

/// One thing that would come back wrong, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub kind: FindingKind,
    /// In words, with its numbers.
    pub message: cad_words::Text,
    /// The bend it is about.
    pub bend: Option<u64>,
    /// Faces of the folded body that show it.
    pub faces: Vec<u32>,
    /// What was measured, in the flat's place.
    pub line: Option<[[f64; 3]; 2]>,
}

/// The limits as they came to here: a range where a limit depends on a bend's radius.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LimitsUsed {
    pub hole_to_bend: f64,
    pub flange: [f64; 2],
    pub relief_width: f64,
    pub relief_depth: [f64; 2],
}

/// What the checks found on one sheet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checked {
    pub findings: Vec<Finding>,
    /// What was looked at, so a clean sheet is seen to have been looked at.
    pub holes: u32,
    pub bends: u32,
    pub used: LimitsUsed,
}

fn d2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn along(a: [f64; 2], d: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + d[0] * t, a[1] + d[1] * t]
}

fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// Whether `degrees` lies on an arc anticlockwise from `from` to `to`, a little past either
/// end counting: `slack` degrees.
fn on_arc(degrees: f64, from: f64, to: f64, slack: f64) -> bool {
    let turn = |v: f64| v.rem_euclid(360.0);
    let span = turn(to - from);
    let at = turn(degrees - from);
    at <= span + slack || at >= 360.0 - slack
}

/// An entity's two ends; none for a whole circle.
fn ends(e: &Entity) -> Option<[[f64; 2]; 2]> {
    match *e {
        Entity::Line { a, b, .. } => Some([a, b]),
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
            Some([at(from), at(to)])
        }
        Entity::Circle { .. } => None,
    }
}

/// A line or a circle's round part, as the crossings read it.
#[derive(Clone, Copy)]
enum Shape2 {
    Segment([f64; 2], [f64; 2]),
    Round {
        centre: [f64; 2],
        radius: f64,
        /// Degrees anticlockwise; none: all of it.
        span: Option<(f64, f64)>,
    },
}

fn shape2(e: &Entity) -> Shape2 {
    match *e {
        Entity::Line { a, b, .. } => Shape2::Segment(a, b),
        Entity::Arc {
            centre,
            radius,
            from,
            to,
            ..
        } => Shape2::Round {
            centre,
            radius,
            span: Some((from, to)),
        },
        Entity::Circle { centre, radius, .. } => Shape2::Round {
            centre,
            radius,
            span: None,
        },
    }
}

fn on_round(p: [f64; 2], centre: [f64; 2], radius: f64, span: Option<(f64, f64)>) -> bool {
    span.is_none_or(|(from, to)| {
        let deg = (p[1] - centre[1]).atan2(p[0] - centre[0]).to_degrees();
        let slack = (JOINT / radius.max(JOINT)).to_degrees();
        on_arc(deg, from, to, slack)
    })
}

/// Where a segment meets a circle, as distances along it from `a`.
fn segment_circle(a: [f64; 2], b: [f64; 2], centre: [f64; 2], radius: f64) -> Vec<f64> {
    let d = sub2(b, a);
    let len = d2(a, b);
    if len <= 0.0 {
        return vec![];
    }
    let way = [d[0] / len, d[1] / len];
    let to = sub2(a, centre);
    let mid = -dot2(to, way);
    let across = cross2(to, way);
    let disc = radius * radius - across * across;
    if disc < -JOINT * radius {
        return vec![];
    }
    let half = disc.max(0.0).sqrt();
    let mut out = vec![];
    for t in [mid - half, mid + half] {
        if (-JOINT..=len + JOINT).contains(&t)
            && !out.iter().any(|o: &f64| (*o - t).abs() < JOINT / 10.0)
        {
            out.push(t);
        }
    }
    out
}

/// Where two entities meet, in the plane.
fn meetings(a: &Entity, b: &Entity) -> Vec<[f64; 2]> {
    match (shape2(a), shape2(b)) {
        (Shape2::Segment(a0, a1), Shape2::Segment(b0, b1)) => {
            let (da, db) = (sub2(a1, a0), sub2(b1, b0));
            let denom = cross2(da, db);
            let (la, lb) = (d2(a0, a1), d2(b0, b1));
            if denom.abs() <= 1e-12 * la * lb {
                return vec![];
            }
            let t = cross2(sub2(b0, a0), db) / denom;
            let u = cross2(sub2(b0, a0), da) / denom;
            let (ta, tb) = (JOINT / la.max(JOINT), JOINT / lb.max(JOINT));
            if (-ta..=1.0 + ta).contains(&t) && (-tb..=1.0 + tb).contains(&u) {
                vec![along(a0, da, t)]
            } else {
                vec![]
            }
        }
        (
            Shape2::Segment(s0, s1),
            Shape2::Round {
                centre,
                radius,
                span,
            },
        )
        | (
            Shape2::Round {
                centre,
                radius,
                span,
            },
            Shape2::Segment(s0, s1),
        ) => {
            let len = d2(s0, s1).max(1e-12);
            let way = [(s1[0] - s0[0]) / len, (s1[1] - s0[1]) / len];
            segment_circle(s0, s1, centre, radius)
                .into_iter()
                .map(|t| along(s0, way, t))
                .filter(|p| on_round(*p, centre, radius, span))
                .collect()
        }
        (
            Shape2::Round {
                centre: c0,
                radius: r0,
                span: s0,
            },
            Shape2::Round {
                centre: c1,
                radius: r1,
                span: s1,
            },
        ) => {
            let apart = d2(c0, c1);
            if apart <= JOINT || apart > r0 + r1 + JOINT || apart < (r0 - r1).abs() - JOINT {
                return vec![];
            }
            let along_centres = (apart * apart + r0 * r0 - r1 * r1) / (2.0 * apart);
            let h = (r0 * r0 - along_centres * along_centres).max(0.0).sqrt();
            let way = [(c1[0] - c0[0]) / apart, (c1[1] - c0[1]) / apart];
            let foot = along(c0, way, along_centres);
            let side = [-way[1], way[0]];
            let mut points = vec![along(foot, side, h)];
            if h > JOINT {
                points.push(along(foot, side, -h));
            }
            points
                .into_iter()
                .filter(|p| on_round(*p, c0, r0, s0) && on_round(*p, c1, r1, s1))
                .collect()
        }
    }
}

/// How far two straight lines lying on one another share, if they do.
fn shared_length(a: &Entity, b: &Entity) -> Option<([f64; 2], [f64; 2])> {
    let (Entity::Line { a: a0, b: a1, .. }, Entity::Line { a: b0, b: b1, .. }) = (a, b) else {
        return None;
    };
    let la = d2(*a0, *a1);
    if la <= JOINT {
        return None;
    }
    let way = [(a1[0] - a0[0]) / la, (a1[1] - a0[1]) / la];
    let off = |p: [f64; 2]| cross2(sub2(p, *a0), way);
    if off(*b0).abs() > JOINT || off(*b1).abs() > JOINT {
        return None;
    }
    let at = |p: [f64; 2]| dot2(sub2(p, *a0), way);
    let (t0, t1) = (at(*b0), at(*b1));
    let lo = t0.min(t1).max(0.0);
    let hi = t0.max(t1).min(la);
    (hi - lo > JOINT).then(|| (along(*a0, way, lo), along(*a0, way, hi)))
}

/// The nearest points between an entity and a segment: on the entity, on the segment.
fn nearest(e: &Entity, s0: [f64; 2], s1: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    let foot = |p: [f64; 2]| {
        let d = sub2(s1, s0);
        let len2 = dot2(d, d).max(1e-24);
        along(s0, d, (dot2(sub2(p, s0), d) / len2).clamp(0.0, 1.0))
    };
    if let Some(p) = meetings(
        e,
        &Entity::Line {
            layer: CUT,
            a: s0,
            b: s1,
        },
    )
    .first()
    {
        return (*p, *p);
    }
    match *e {
        Entity::Circle { centre, radius, .. } => {
            let q = foot(centre);
            let d = d2(centre, q).max(1e-12);
            let way = [(q[0] - centre[0]) / d, (q[1] - centre[1]) / d];
            (along(centre, way, radius), q)
        }
        Entity::Line { a, b, .. } => {
            let mut best = (a, foot(a));
            let mut consider = |p: [f64; 2], q: [f64; 2]| {
                if d2(p, q) < d2(best.0, best.1) {
                    best = (p, q);
                }
            };
            consider(b, foot(b));
            // from the segment's own ends to the line
            let d = sub2(b, a);
            let len2 = dot2(d, d).max(1e-24);
            for q in [s0, s1] {
                let p = along(a, d, (dot2(sub2(q, a), d) / len2).clamp(0.0, 1.0));
                consider(p, q);
            }
            best
        }
        Entity::Arc {
            centre,
            radius,
            from,
            to,
            ..
        } => {
            let span = (to - from).rem_euclid(360.0).to_radians();
            let step = 2.0 * (1.0 - (SAG / radius.max(SAG)).min(1.0)).acos();
            let count = ((span / step.max(1e-3)).ceil() as usize).clamp(4, 2000);
            let mut best: Option<([f64; 2], [f64; 2])> = None;
            for i in 0..=count {
                let angle = from.to_radians() + span * i as f64 / count as f64;
                let p = [
                    centre[0] + radius * angle.cos(),
                    centre[1] + radius * angle.sin(),
                ];
                let q = foot(p);
                if best.is_none_or(|(a, b)| d2(p, q) < d2(a, b)) {
                    best = Some((p, q));
                }
            }
            best.unwrap_or((s0, s0))
        }
    }
}

/// How far along a ray an entity first is, past where it starts.
fn ray_to(o: [f64; 2], way: [f64; 2], e: &Entity) -> Option<f64> {
    const FAR: f64 = 1e7;
    let end = along(o, way, FAR);
    meetings(
        e,
        &Entity::Line {
            layer: CUT,
            a: o,
            b: end,
        },
    )
    .into_iter()
    .map(|p| dot2(sub2(p, o), way))
    .filter(|t| *t > 1e-6)
    .min_by(f64::total_cmp)
}

/// Each entity's connected set of ends: one closed outline each, unless two have crossed
/// without sharing an end.
fn groups(entities: &[Piece]) -> Vec<Vec<usize>> {
    let n = entities.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for i in 0..n {
        let Some(a) = ends(&entities[i].curve) else {
            continue;
        };
        for (j, other) in entities.iter().enumerate().skip(i + 1) {
            let Some(b) = ends(&other.curve) else {
                continue;
            };
            if a.iter().any(|p| b.iter().any(|q| d2(*p, *q) <= JOINT)) {
                let (x, y) = (find(&mut parent, i), find(&mut parent, j));
                parent[x] = y;
            }
        }
    }
    let mut by: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        by.entry(find(&mut parent, i)).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = by.into_values().collect();
    out.sort_by_key(|g| g[0]);
    out
}

/// Two entities meeting: which, where, and how far along if they lie on one another.
type Hit = (usize, usize, [f64; 2], Option<[f64; 2]>);
/// How near a hole is to a bend, between which points, and the bend's number.
type NearBend = (f64, [f64; 2], [f64; 2], usize);
/// A leg's length, the straight part measured, its bend's number and radius.
type Leg = (f64, [f64; 2], [f64; 2], usize, f64);

/// One entity of the outline and the folded faces along it.
struct Piece {
    curve: Entity,
    walls: Vec<u32>,
    low: [f64; 2],
    high: [f64; 2],
}

/// A bend piece's two lines in the plane: where it starts, on each side.
struct Starts {
    bend: u64,
    /// Its number in Bend Data.
    number: usize,
    piece: FlatBend,
    lines: [([f64; 2], [f64; 2]); 2],
    /// Out of the bend, from each line.
    out: [[f64; 2]; 2],
}

/// The outline's entities, with the folded faces along each where `walls` asks: only a
/// finding needs them.
fn outline_pieces(
    o: &FlatOutline,
    flat2: &impl Fn([f64; 3]) -> [f64; 2],
    walls: bool,
) -> Result<Vec<Piece>, cad_occt::OcctError> {
    let t = &o.wires.topology;
    let mut pieces = vec![];
    for e in 1..=t.edges.len() as u32 {
        let info = &t.edges[e as usize - 1];
        if info.degenerated {
            continue;
        }
        // the folded edge it came from, by where its middle landed
        let walls = o
            .laid
            .iter()
            .filter(|_| walls)
            .min_by(|a, b| {
                let dist = |l: &super::unfold::LaidEdge| super::norm(sub(l.middle, info.middle));
                dist(a).total_cmp(&dist(b))
            })
            .map(|l| l.walls.clone())
            .unwrap_or_default();
        for curve in entities_of_edge(&o.wires, e, flat2)? {
            let (low, high) = curve.extent();
            pieces.push(Piece {
                curve,
                walls: walls.clone(),
                low,
                high,
            });
        }
    }
    Ok(pieces)
}

fn overlapping(a: &Piece, b: &Piece) -> bool {
    a.low[0] <= b.high[0] + JOINT
        && b.low[0] <= a.high[0] + JOINT
        && a.low[1] <= b.high[1] + JOINT
        && b.low[1] <= a.high[1] + JOINT
}

/// The flat's outline crossing or lying along itself, each place once. `joined` says
/// whether two folded faces meet, a wall and the bend it stands on.
fn overlaps(
    pieces: &[Piece],
    joined: &impl Fn(u32, u32) -> bool,
    to3: &impl Fn([f64; 2]) -> [f64; 3],
    cancel: &Cancel,
) -> Result<Vec<Finding>, Unfold> {
    // each crossing and which two entities, with a line each shared stretch
    let mut hits: Vec<Hit> = vec![];
    for i in 0..pieces.len() {
        if cancel.is_cancelled() {
            return Err(Unfold::Cancelled);
        }
        let a = &pieces[i];
        let a_ends = ends(&a.curve);
        for (j, b) in pieces.iter().enumerate().skip(i + 1) {
            if !overlapping(a, b) {
                continue;
            }
            if let Some((p, q)) = shared_length(&a.curve, &b.curve) {
                hits.push((i, j, p, Some(q)));
                continue;
            }
            let b_ends = ends(&b.curve);
            for p in meetings(&a.curve, &b.curve) {
                let at_end = |e: &Option<[[f64; 2]; 2]>| {
                    e.is_some_and(|e| e.iter().any(|q| d2(*q, p) <= JOINT * 2.0))
                };
                // two edges joining, where they are meant to
                if at_end(&a_ends) && at_end(&b_ends) {
                    continue;
                }
                hits.push((i, j, p, None));
            }
        }
    }
    // the same two walls crossing, whichever of their edges or their bends' do it
    let walls_of = |i: usize, k: usize| {
        let (a, b) = (&pieces[i].walls, &pieces[k].walls);
        a.iter().any(|f| b.iter().any(|g| f == g || joined(*f, *g)))
    };
    // those sharing an entity, or between the same two walls, are one place
    let mut clusters: Vec<Vec<usize>> = vec![];
    for h in 0..hits.len() {
        let touching: Vec<usize> = clusters
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.iter().any(|&o| {
                    let (a, b) = (&hits[o], &hits[h]);
                    a.0 == b.0
                        || a.0 == b.1
                        || a.1 == b.0
                        || a.1 == b.1
                        || (walls_of(a.0, b.0) && walls_of(a.1, b.1))
                        || (walls_of(a.0, b.1) && walls_of(a.1, b.0))
                })
            })
            .map(|(i, _)| i)
            .collect();
        let mut merged = vec![h];
        for i in touching.into_iter().rev() {
            merged.extend(clusters.remove(i));
        }
        clusters.push(merged);
    }
    let mut out = vec![];
    for cluster in clusters {
        let mut faces = vec![];
        let mut points = vec![];
        let mut shared = 0.0;
        for &h in &cluster {
            let (i, j, p, q) = hits[h];
            for piece in [&pieces[i], &pieces[j]] {
                for &f in &piece.walls {
                    if !faces.contains(&f) {
                        faces.push(f);
                    }
                }
            }
            points.push(p);
            if let Some(q) = q {
                shared += d2(p, q);
                points.push(q);
            }
        }
        let first = points[0];
        let far = points
            .iter()
            .copied()
            .max_by(|a, b| d2(*a, first).total_cmp(&d2(*b, first)))
            .unwrap_or(first);
        // one point alone is marked by a short stroke through it
        let line = if d2(first, far) > 0.5 {
            [to3(first), to3(far)]
        } else {
            [
                to3([first[0] - 1.5, first[1] - 1.5]),
                to3([first[0] + 1.5, first[1] + 1.5]),
            ]
        };
        let message = if shared > 0.0 {
            words::the_flat_lies_along_itself_for(mm(shared))
        } else {
            cad_words::Text::from(words::THE_FLAT_OVERLAPS_ITSELF_HERE_IT)
        };
        out.push(Finding {
            kind: FindingKind::Overlap,
            message,
            bend: None,
            faces,
            line: Some(line),
        });
    }
    Ok(out)
}

/// A length as a finding says it.
fn mm(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} mm")
}

/// Each bend as one, over all its pieces. A bend's line stops where a hole crosses it, so
/// a hole would be measured to the ends of the pieces either side of it instead of being
/// seen to cross; a hole beside a bend is near it wherever the metal has gone.
fn whole_bends(starts: &[Starts]) -> Vec<Starts> {
    let mut out: Vec<Starts> = vec![];
    for s in starts {
        let Some(w) = out.iter_mut().find(|w| w.bend == s.bend) else {
            out.push(Starts {
                bend: s.bend,
                number: s.number,
                piece: s.piece.clone(),
                lines: s.lines,
                out: s.out,
            });
            continue;
        };
        for side in 0..2 {
            let (a, b) = w.lines[side];
            let len = d2(a, b).max(1e-12);
            let way = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let at = |p: [f64; 2]| dot2(sub2(p, a), way);
            let (p, q) = s.lines[side];
            let lo = at(p).min(at(q)).min(0.0);
            let hi = at(p).max(at(q)).max(len);
            w.lines[side] = (along(a, way, lo), along(a, way, hi));
        }
    }
    out
}

/// Holes and other cut-outs nearer a bend's start than the limit, each with each bend once.
fn holes_near_bends(
    pieces: &[Piece],
    loops: &[Vec<usize>],
    starts: &[Starts],
    bend_faces_of: &HashMap<u64, Vec<u32>>,
    limit: f64,
    to3: &impl Fn([f64; 2]) -> [f64; 3],
) -> Vec<Finding> {
    let mut out = vec![];
    for hole in loops {
        let is_round = hole
            .iter()
            .all(|&i| matches!(pieces[i].curve, Entity::Circle { .. } | Entity::Arc { .. }));
        let word = if is_round {
            words::A_HOLE
        } else {
            words::A_CUT_OUT
        };
        let mut walls: Vec<u32> = hole
            .iter()
            .flat_map(|&i| pieces[i].walls.iter().copied())
            .collect();
        walls.sort_unstable();
        walls.dedup();
        // the nearest of each bend's pieces and start lines
        let mut by_bend: HashMap<u64, NearBend> = HashMap::new();
        for s in starts {
            for (s0, s1) in s.lines {
                for &i in hole {
                    let (p, q) = nearest(&pieces[i].curve, s0, s1);
                    let d = d2(p, q);
                    let e = by_bend.entry(s.bend).or_insert((d, p, q, s.number));
                    if d < e.0 {
                        *e = (d, p, q, s.number);
                    }
                }
            }
            // wholly on the bend: nearer than either line says
            let any = hole.first().map(|&i| ends(&pieces[i].curve));
            let probe = match any.flatten() {
                Some([a, _]) => Some(a),
                None => hole.first().and_then(|&i| match pieces[i].curve {
                    Entity::Circle { centre, .. } => Some(centre),
                    _ => None,
                }),
            };
            if let Some(p) = probe
                && between_starts(s, p)
            {
                by_bend.insert(s.bend, (0.0, p, p, s.number));
            }
        }
        let mut near: Vec<(u64, NearBend)> = by_bend
            .into_iter()
            .filter(|(_, (d, ..))| *d < limit - 1e-9)
            .collect();
        near.sort_by(|a, b| a.1.0.total_cmp(&b.1.0).then(a.0.cmp(&b.0)));
        for (bend, (d, p, q, number)) in near {
            let message = if d <= 1e-6 {
                words::word_runs_onto_bend_number_it(number, word)
            } else {
                words::word_is_mm_from_where_bend(mm(limit), mm(d), number, word)
            };
            let mut faces = walls.clone();
            faces.extend(bend_faces_of.get(&bend).into_iter().flatten().copied());
            out.push(Finding {
                kind: FindingKind::HoleNearBend,
                message,
                bend: Some(bend),
                faces,
                line: Some([to3(p), to3(q)]),
            });
        }
    }
    out
}

/// Whether a point lies across a bend piece, between where it starts on each side.
fn between_starts(s: &Starts, p: [f64; 2]) -> bool {
    let ((a0, a1), (b0, _)) = (s.lines[0], s.lines[1]);
    let way = sub2(a1, a0);
    let len = d2(a0, a1).max(1e-12);
    let w = [way[0] / len, way[1] / len];
    let along_it = dot2(sub2(p, a0), w);
    if !(0.0..=len).contains(&along_it) {
        return false;
    }
    let across = sub2(b0, a0);
    let width = (across[0].hypot(across[1])).max(1e-12);
    let c = [across[0] / width, across[1] / width];
    let over = dot2(sub2(p, a0), c);
    (1e-6..=width - 1e-6).contains(&over)
}

/// A leg shorter than a brake can hold, each side of each bend once, by the longest it
/// is anywhere along the bend: a brake holds a leg by its longest part.
fn short_flanges(
    pieces: &[Piece],
    starts: &[Starts],
    thickness: f64,
    limits: &SheetLimits,
    bend_faces_of: &HashMap<u64, Vec<u32>>,
    to3: &impl Fn([f64; 2]) -> [f64; 3],
) -> Vec<Finding> {
    // bend and side: the longest leg, and where
    let mut legs: HashMap<(u64, usize), Leg> = HashMap::new();
    for s in starts {
        // a hem's leg is folded in steps, and no leg of it goes in a brake's die alone
        if s.piece.angle >= DEDUCTION_MAX_ANGLE {
            continue;
        }
        let setback = (s.piece.radius + thickness) * (s.piece.angle.to_radians() / 2.0).tan();
        for side in 0..2 {
            let (a, b) = s.lines[side];
            let way = s.out[side];
            for n in 0..SAMPLES {
                let o = along(a, sub2(b, a), (n as f64 + 0.5) / SAMPLES as f64);
                // to the first thing it meets: the outline, or where another bend starts
                let mut first: Option<f64> = None;
                let mut take = |t: Option<f64>| {
                    if let Some(t) = t
                        && first.is_none_or(|f| t < f)
                    {
                        first = Some(t);
                    }
                };
                for piece in pieces {
                    take(ray_to(o, way, &piece.curve));
                }
                for other in starts {
                    for (i, (o0, o1)) in other.lines.iter().enumerate() {
                        // its own start lines lie behind it
                        if other.bend == s.bend && i == side {
                            continue;
                        }
                        take(ray_to(
                            o,
                            way,
                            &Entity::Line {
                                layer: CUT,
                                a: *o0,
                                b: *o1,
                            },
                        ));
                    }
                }
                let Some(straight) = first else {
                    continue;
                };
                let leg = straight + setback;
                let e = legs.entry((s.bend, side)).or_insert((
                    leg,
                    o,
                    along(o, way, straight),
                    s.number,
                    s.piece.radius,
                ));
                if leg > e.0 {
                    *e = (leg, o, along(o, way, straight), s.number, s.piece.radius);
                }
            }
        }
    }
    let mut keys: Vec<(u64, usize)> = legs.keys().copied().collect();
    keys.sort_unstable();
    let mut out = vec![];
    for key in keys {
        let (leg, a, b, number, radius) = legs[&key];
        let limit = limits.flange_at(radius, thickness);
        if leg < limit - 1e-9 {
            out.push(Finding {
                kind: FindingKind::ShortFlange,
                message: words::the_leg_at_bend_number_is(mm(leg), mm(limit), number),
                bend: Some(key.0),
                faces: bend_faces_of.get(&key.0).cloned().unwrap_or_default(),
                line: Some([to3(a), to3(b)]),
            });
        }
    }
    out
}

/// A frame in the flat's plane, a point and two directions. Any will do: the flat is
/// measured in it, not drawn.
fn frame(outline: &FlatOutline) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let n = outline.normal;
    let seed = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = unit(cross(n, seed)).unwrap_or(seed);
    let origin = outline
        .wires
        .topology
        .edges
        .first()
        .map_or([0.0; 3], |e| e.start);
    (origin, u, cross(n, u))
}

/// Whether an outline crosses itself: two of its lines passing through one another, not
/// joined or only touching at an end. Two walls lie over one another there, and OCCT may
/// still make one face of it, the overlap taken out as a hole.
pub(super) fn crosses_itself(
    outline: &FlatOutline,
    cancel: &Cancel,
) -> Result<bool, cad_occt::OcctError> {
    let (origin, u, v) = frame(outline);
    let flat2 = |p: [f64; 3]| {
        let q = sub(p, origin);
        [dot(q, u), dot(q, v)]
    };
    let mut pieces = outline_pieces(outline, &flat2, false)?;
    // in order along x, so each is held against those it can reach alone
    pieces.sort_by(|a, b| a.low[0].total_cmp(&b.low[0]));
    let all: Vec<_> = pieces.iter().map(|p| ends(&p.curve)).collect();
    let inside =
        |i: usize, p: [f64; 2]| all[i].is_none_or(|e| e.iter().all(|q| d2(*q, p) > JOINT * 2.0));
    for (i, a) in pieces.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(cad_occt::OcctError::Cancelled);
        }
        for (j, b) in pieces.iter().enumerate().skip(i + 1) {
            if b.low[0] > a.high[0] + JOINT {
                break;
            }
            if overlapping(a, b)
                && shared_length(&a.curve, &b.curve).is_none()
                && meetings(&a.curve, &b.curve)
                    .iter()
                    .any(|&p| inside(i, p) && inside(j, p))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Reads a sheet for what would come back wrong. `own` gives a bend's own rule. Refused
/// only where it has no flat outline to read at all.
pub fn sheet_checks(
    body: &Body,
    own: &dyn Fn(u64) -> Option<BendRule>,
    limits: &SheetLimits,
    cancel: &Cancel,
) -> Result<Checked, Unfold> {
    let Some(sheet) = body.sheet.as_deref() else {
        return Err(Unfold::Refused {
            message: cad_words::Text::from(words::IT_IS_NOT_A_SHEET_METAL),
            at: None,
        });
    };
    let t = sheet.thickness;
    let outline = flat_outline(body, own, cancel)?;
    let (origin, u, v) = frame(&outline);
    let flat2 = |p: [f64; 3]| {
        let q = sub(p, origin);
        [dot(q, u), dot(q, v)]
    };
    let to3 = |p: [f64; 2]| add(add(origin, scaled(u, p[0])), scaled(v, p[1]));
    let failed = |e: cad_occt::OcctError| match e {
        cad_occt::OcctError::Cancelled => Unfold::Cancelled,
        cad_occt::OcctError::Failed(raw) => Unfold::Refused {
            message: words::its_flat_could_not_be_read(&raw),
            at: None,
        },
    };
    let pieces = outline_pieces(&outline, &flat2, true).map_err(failed)?;
    let number_of = |bend: u64| {
        sheet
            .bends
            .iter()
            .position(|b| b.id == bend)
            .map_or(0, |i| i + 1)
    };
    let starts: Vec<Starts> = outline
        .bends
        .iter()
        .filter_map(|b| {
            let (a, c) = (flat2(b.from), flat2(b.to));
            let len = d2(a, c);
            if len <= 1e-9 {
                return None;
            }
            let way = [(c[0] - a[0]) / len, (c[1] - a[1]) / len];
            let side = [-way[1], way[0]];
            let half = b.allowance / 2.0;
            Some(Starts {
                bend: b.bend,
                number: number_of(b.bend),
                piece: b.clone(),
                lines: [
                    (along(a, side, half), along(c, side, half)),
                    (along(a, side, -half), along(c, side, -half)),
                ],
                out: [side, [-side[0], -side[1]]],
            })
        })
        .collect();
    let bend_faces_of = bend_faces(body);

    let t_folded = &body.shape.topology;
    let joined = |f: u32, g: u32| {
        let of_g = t_folded.edges_of_face(g);
        t_folded.edges_of_face(f).iter().any(|e| of_g.contains(e))
    };
    let mut findings = overlaps(&pieces, &joined, &to3, cancel)?;
    // the largest is the sheet's own outline; any other is cut out of it
    let mut loops = groups(&pieces);
    let area = |g: &Vec<usize>| {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for &i in g {
            let (l, h) = (pieces[i].low, pieces[i].high);
            lo = [lo[0].min(l[0]), lo[1].min(l[1])];
            hi = [hi[0].max(h[0]), hi[1].max(h[1])];
        }
        (hi[0] - lo[0]) * (hi[1] - lo[1])
    };
    if let Some(outer) =
        (0..loops.len()).max_by(|a, b| area(&loops[*a]).total_cmp(&area(&loops[*b])))
    {
        loops.remove(outer);
    }
    let hole_limit = limits.hole_to_bend_at(t);
    findings.extend(holes_near_bends(
        &pieces,
        &loops,
        &whole_bends(&starts),
        &bend_faces_of,
        hole_limit,
        &to3,
    ));
    findings.extend(short_flanges(
        &pieces,
        &starts,
        t,
        limits,
        &bend_faces_of,
        &to3,
    ));
    // reliefs, and what its table covers
    let mut used = LimitsUsed {
        hole_to_bend: hole_limit,
        flange: [f64::INFINITY, 0.0],
        relief_width: limits.relief_width_at(t),
        relief_depth: [f64::INFINITY, 0.0],
    };
    for (i, b) in sheet.bends.iter().enumerate() {
        let number = i + 1;
        let faces = bend_faces_of.get(&b.id).cloned().unwrap_or_default();
        if b.angle < DEDUCTION_MAX_ANGLE {
            let leg = limits.flange_at(b.radius, t);
            used.flange = [used.flange[0].min(leg), used.flange[1].max(leg)];
        }
        let depth = limits.relief_depth_at(b.radius);
        used.relief_depth = [
            used.relief_depth[0].min(depth),
            used.relief_depth[1].max(depth),
        ];
        for r in &b.reliefs {
            if r.width < used.relief_width - 1e-9 {
                findings.push(Finding {
                    kind: FindingKind::SmallRelief,
                    message: words::a_relief_at_bend_number_is(
                        number,
                        mm(used.relief_width),
                        mm(r.width),
                    ),
                    bend: Some(b.id),
                    faces: faces.clone(),
                    line: None,
                });
            }
            if r.depth < depth - 1e-9 {
                findings.push(Finding {
                    kind: FindingKind::SmallRelief,
                    message: words::a_relief_at_bend_number_runs(mm(r.depth), mm(depth), number),
                    bend: Some(b.id),
                    faces: faces.clone(),
                    line: None,
                });
            }
        }
        let r_over_t = b.radius / t;
        let rule = own(b.id).unwrap_or_else(|| sheet.rule.clone());
        let covers = match &rule {
            BendRule::Material { table, .. } => Some(table.covers(t)),
            BendRule::Table(table) => {
                let rows = table.rows();
                Some((rows[0].r_over_t, rows[rows.len() - 1].r_over_t))
            }
            _ => None,
        };
        // one row is one K at any radius: nothing to be past
        if let Some((low, high)) = covers.filter(|(low, high)| low < high)
            && !(low - 1e-9..=high + 1e-9).contains(&r_over_t)
        {
            let k = sheet.length_of(b, Some(&rule)).map_or_else(
                |_| cad_words::Text::from(words::ITS_NEAREST),
                |l| cad_words::Text::verbatim(format!("{:.3}", l.k)),
            );
            let (word, end) = if r_over_t < low {
                ("below", low)
            } else {
                ("above", high)
            };
            findings.push(Finding {
                kind: FindingKind::RadiusOffTable,
                message: words::bend_number_s_r_t_of(
                    format!("{end:.2}"),
                    k,
                    number,
                    format!("{r_over_t:.2}"),
                    word,
                ),
                bend: Some(b.id),
                faces,
                line: None,
            });
        }
    }
    if used.flange[0] > used.flange[1] {
        used.flange = [0.0; 2];
    }
    if used.relief_depth[0] > used.relief_depth[1] {
        used.relief_depth = [0.0; 2];
    }
    findings.sort_by_key(|f| f.kind);
    Ok(Checked {
        findings,
        holes: loops.len() as u32,
        bends: sheet.bends.len() as u32,
        used,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: [f64; 2], b: [f64; 2]) -> Entity {
        Entity::Line { layer: CUT, a, b }
    }

    fn circle(centre: [f64; 2], radius: f64) -> Entity {
        Entity::Circle {
            layer: CUT,
            centre,
            radius,
        }
    }

    fn arc(centre: [f64; 2], radius: f64, from: f64, to: f64) -> Entity {
        Entity::Arc {
            layer: CUT,
            centre,
            radius,
            from,
            to,
        }
    }

    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        d2(a, b) < 1e-9
    }

    #[test]
    fn lines_meet_only_where_both_reach() {
        let a = line([0.0, 0.0], [10.0, 0.0]);
        assert!(near(
            meetings(&a, &line([5.0, -1.0], [5.0, 1.0]))[0],
            [5.0, 0.0]
        ));
        assert!(meetings(&a, &line([5.0, 1.0], [5.0, 2.0])).is_empty());
        assert!(meetings(&a, &line([11.0, -1.0], [11.0, 1.0])).is_empty());
        assert!(
            meetings(&a, &line([0.0, 1.0], [10.0, 1.0])).is_empty(),
            "parallel"
        );
    }

    #[test]
    fn an_arc_meets_only_on_its_own_part() {
        let top = arc([0.0, 0.0], 5.0, 0.0, 180.0);
        assert_eq!(meetings(&top, &line([-10.0, 3.0], [10.0, 3.0])).len(), 2);
        assert!(
            meetings(&top, &line([-10.0, -3.0], [10.0, -3.0])).is_empty(),
            "its other half"
        );
        assert_eq!(
            meetings(&circle([0.0, 0.0], 5.0), &line([-10.0, -3.0], [10.0, -3.0])).len(),
            2
        );
        // an arc running through 0°
        let right = arc([0.0, 0.0], 5.0, 270.0, 90.0);
        assert_eq!(meetings(&right, &line([0.0, 0.0], [10.0, 0.0])).len(), 1);
        assert!(meetings(&right, &line([0.0, 0.0], [-10.0, 0.0])).is_empty());
    }

    #[test]
    fn circles_meet_at_two_places_at_most() {
        let a = circle([0.0, 0.0], 5.0);
        assert_eq!(meetings(&a, &circle([6.0, 0.0], 5.0)).len(), 2);
        assert_eq!(meetings(&a, &circle([10.0, 0.0], 5.0)).len(), 1, "touching");
        assert!(meetings(&a, &circle([20.0, 0.0], 5.0)).is_empty());
        assert!(
            meetings(&a, &circle([0.0, 0.0], 2.0)).is_empty(),
            "one inside"
        );
        // on their own arcs only
        assert!(meetings(&arc([0.0, 0.0], 5.0, 90.0, 270.0), &circle([6.0, 0.0], 5.0)).is_empty());
    }

    #[test]
    fn lines_on_one_another_share_what_they_share() {
        let a = line([0.0, 0.0], [10.0, 0.0]);
        let (p, q) = shared_length(&a, &line([4.0, 0.0], [20.0, 0.0])).unwrap();
        assert!(near(p, [4.0, 0.0]) && near(q, [10.0, 0.0]));
        assert!(
            shared_length(&a, &line([10.0, 0.0], [20.0, 0.0])).is_none(),
            "an end only"
        );
        assert!(
            shared_length(&a, &line([4.0, 0.1], [20.0, 0.1])).is_none(),
            "beside it"
        );
    }

    #[test]
    fn the_nearest_of_each_kind_is_exact() {
        let (s0, s1) = ([0.0, 0.0], [10.0, 0.0]);
        let (p, q) = nearest(&circle([5.0, 4.0], 1.5), s0, s1);
        assert!((d2(p, q) - 2.5).abs() < 1e-9);
        assert!(near(q, [5.0, 0.0]));
        let (p, q) = nearest(&line([12.0, 3.0], [12.0, 9.0]), s0, s1);
        assert!(near(p, [12.0, 3.0]) && near(q, [10.0, 0.0]));
        let (p, q) = nearest(&line([-1.0, 2.0], [11.0, 2.0]), s0, s1);
        assert!(
            (d2(p, q) - 2.0).abs() < 1e-9,
            "parallel, over its whole length"
        );
        let (p, q) = nearest(&arc([5.0, 5.0], 2.0, 180.0, 360.0), s0, s1);
        assert!((d2(p, q) - 3.0).abs() < 1e-3);
        // crossing it is none
        let (p, q) = nearest(&circle([5.0, 0.5], 1.5), s0, s1);
        assert!(d2(p, q) < 1e-9);
    }

    #[test]
    fn a_ray_stops_at_the_first_thing_past_its_start() {
        let o = [0.0, 0.0];
        let way = [1.0, 0.0];
        let t = ray_to(o, way, &line([5.0, -1.0], [5.0, 1.0])).unwrap();
        assert!((t - 5.0).abs() < 1e-9);
        assert!(
            ray_to(o, way, &line([-5.0, -1.0], [-5.0, 1.0])).is_none(),
            "behind it"
        );
        let t = ray_to(o, way, &circle([10.0, 0.0], 2.0)).unwrap();
        assert!((t - 8.0).abs() < 1e-9);
    }
}
