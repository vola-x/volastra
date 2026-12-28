//! An offset's round that its distance has used up. Offset a chain by more than a round's radius and that
//! round has nothing left of it: the curves either side of it meet at a
//! corner instead, and the round is *absorbed* there.
//!
//! **An absorbed round stays in the sketch, as an arc of radius 0 at the
//! corner** (`Geometry::is_dot`). Its place in the list, its lasting tag and
//! its tie are its own still, so nothing that names it is lost, and its
//! ends and its centre are the corner, so what is attached to it follows.
//! When the distance or the source's radius leaves it a radius again it is
//! the round it was. Which rounds are absorbed is read from the sources'
//! radii and the ties' distances alone, never from what was absorbed
//! before, so a value typed, a variable, a configuration, a rebuild and a
//! drag all come to the same.
//!
//! What the solver is given for one:
//! - its tie holds its radius at 0 and its angles at its source's
//!   (`build`'s `offset`), its centre left to the corner;
//! - the engine's own coincidents (`RelationIn::internal`, never blamed, in
//!   no report) join the ends either side of it, and its centre to them;
//! - a relation on its ends or centre holds the corner, one on its edge
//!   goes through the corner, and one that needs a radius (a radius, an
//!   equal, a fix) or that would hold the corner to itself waits.
//!
//! **A corner is never made by moving the curves offset.** Two offsets that
//! never cross (a slot's sides) can be made to by turning their sources a
//! little, and the solver would, calling it solved. So each corner is first
//! worked out with everything but the offset's own curves held where it is
//! ([`crossed`]), and must be on both, cut back and not carried on
//! ([`corners`]); the sketch is solved from there. Where there is no such
//! corner the distance is refused, naming the rounds' ties.

use crate::build::{Input, Ref, RelationIn, Target};
use crate::geom::{Plain, spline_closest};
use crate::session::{Drag, Solution, Solver};
use crate::{input_of, write};
use cad_protocol::sketch::{
    ConstraintKind, GeoId, GeoRef, Geometry, PointPos, SketchState, SolveStatus,
};
use std::f64::consts::TAU;

/// A round of no more than this is absorbed (mm): what the sketcher calls
/// nothing (`cad_sketch::geometry::DEGENERATE`).
const LEAST: f64 = 1e-6;
/// How near two ends that meet are (mm), solved ends being far nearer.
const TOUCH: f64 = 1e-5;

/// What is asked of the solver.
pub(crate) enum How {
    Solve,
    Relate { added: Vec<usize>, picks: Vec<Ref> },
    Drag(Drag),
}

/// One of an offset's ties, which holds: the curve `off` the offset of
/// `source` by `d`, or (`corner`) a round about a corner of the sources.
struct Tie {
    relation: usize,
    source: GeoId,
    off: usize,
    d: f64,
    lead: Option<GeoId>,
    corner: bool,
}

/// Absorbed rounds at one corner, and the ends of the curves that meet there:
/// two, one where the offset ends at the round, none where the curves either
/// side were deleted.
#[derive(Clone, Debug, PartialEq)]
struct Corner {
    dots: Vec<usize>,
    ends: Vec<(usize, PointPos)>,
}

fn curve(s: &SketchState, g: GeoId) -> Option<&Geometry> {
    match g.0 {
        i if i >= 0 => s.geometry.get(i as usize),
        i if i <= -3 => s.external.get((-3 - i) as usize),
        _ => None,
    }
    .map(|i| &i.geometry)
}

fn end_of(g: &Geometry, pos: PointPos) -> Option<[f64; 2]> {
    match (g, pos) {
        (Geometry::Line { start, .. }, PointPos::Start) => Some(*start),
        (Geometry::Line { end, .. }, PointPos::End) => Some(*end),
        (
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            },
            PointPos::Start | PointPos::End,
        ) => {
            let a = if pos == PointPos::Start {
                start_angle
            } else {
                end_angle
            };
            Some([center[0] + radius * a.cos(), center[1] + radius * a.sin()])
        }
        (
            Geometry::BSpline {
                poles,
                periodic: false,
                ..
            },
            _,
        ) if pos == PointPos::Start => poles.first().copied(),
        (
            Geometry::BSpline {
                poles,
                periodic: false,
                ..
            },
            _,
        ) if pos == PointPos::End => poles.last().copied(),
        _ => None,
    }
}

const ENDS: [PointPos; 2] = [PointPos::Start, PointPos::End];

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < TOUCH
}

/// Whether an end of one curve is where an end of the other is.
fn touch(s: &SketchState, a: usize, b: usize) -> bool {
    let at = |i: usize, p| end_of(&s.geometry[i].geometry, p);
    ENDS.iter().any(|&p| {
        ENDS.iter()
            .any(|&q| at(a, p).zip(at(b, q)).is_some_and(|(x, y)| near(x, y)))
    })
}

fn ties(s: &SketchState) -> Vec<Tie> {
    let n = s.geometry.len() as i32;
    s.constraints
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == ConstraintKind::Offset && c.active && c.driving)
        .filter_map(|(relation, c)| {
            let off = c
                .second
                .filter(|r| r.pos == PointPos::None && r.geo.0 >= 0 && r.geo.0 < n)?
                .geo;
            let corner = c.first.pos != PointPos::None;
            Some(Tie {
                relation,
                source: c.first.geo,
                off: off.0 as usize,
                d: c.value.filter(|v| v.is_finite())?,
                lead: c.third.filter(|_| !corner).map(|r| r.geo),
                corner,
            })
        })
        .collect()
}

/// The radius the ties give the arc `g`, its source's less the distance, or
/// its own where it is no offset. `depth` bounds an offset of an offset.
fn radius(s: &SketchState, ties: &[Tie], g: GeoId, depth: usize) -> Option<f64> {
    let (Geometry::Arc { radius: r, .. } | Geometry::Circle { radius: r, .. }) = curve(s, g)?
    else {
        return None;
    };
    let tie = ties.iter().find(|t| t.off as i32 == g.0);
    match tie {
        Some(t) if depth > 0 => match curve(s, t.source) {
            Some(Geometry::Arc { .. } | Geometry::Circle { .. }) if !t.corner => {
                Some((radius(s, ties, t.source, depth - 1)? - t.d).max(0.0))
            }
            // a round about a corner, as far from it as the offset
            _ => Some(t.d.abs()),
        },
        _ => Some(*r),
    }
}

/// Whether a tie is of an arc or a circle to its own offset.
fn round(s: &SketchState, t: &Tie) -> bool {
    let is =
        |g: Option<&Geometry>| matches!(g, Some(Geometry::Arc { .. } | Geometry::Circle { .. }));
    !t.corner && is(curve(s, t.source)) && is(curve(s, GeoId(t.off as i32)))
}

/// The rounds the ties leave no radius, the sources as `sources` has them:
/// each tie's place in `ties`.
fn used_up(sources: &SketchState, ties: &[Tie]) -> Vec<usize> {
    (0..ties.len())
        .filter(|&k| {
            let t = &ties[k];
            round(sources, t)
                && radius(sources, ties, GeoId(t.off as i32), ties.len())
                    .is_some_and(|r| r <= LEAST)
        })
        .collect()
}

/// The corners the rounds used up are absorbed at, the sources as `sources`
/// has them and what meets what as `drawn` does; or the relations of the
/// rounds that can be absorbed nowhere (a round alone, one beside a round
/// about a corner, a curve left with both its ends at one corner).
fn corners_of(sources: &SketchState, drawn: &SketchState) -> Result<Vec<Corner>, Vec<usize>> {
    let ties = ties(sources);
    let gone = used_up(sources, &ties);
    let mut groups: Vec<Vec<usize>> = vec![];
    for &k in &gone {
        let meets =
            |&j: &usize| ties[j].lead == ties[k].lead && touch(drawn, ties[j].off, ties[k].off);
        let (with, rest): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|g: &Vec<usize>| g.iter().any(meets));
        groups = rest;
        groups.push(with.into_iter().flatten().chain([k]).collect());
    }
    let mut out = vec![];
    let mut bad = vec![];
    for mut g in groups {
        g.sort_unstable();
        let mut ends = vec![];
        let mut ok = true;
        for (j, t) in ties.iter().enumerate() {
            if gone.contains(&j) {
                continue;
            }
            for pos in ENDS {
                let Some(p) = end_of(&drawn.geometry[t.off].geometry, pos) else {
                    continue;
                };
                let here = g.iter().any(|&k| {
                    ENDS.iter().any(|&q| {
                        end_of(&drawn.geometry[ties[k].off].geometry, q).is_some_and(|x| near(x, p))
                    })
                });
                if here && t.corner {
                    ok = false;
                } else if here && t.lead == ties[g[0]].lead {
                    ends.push((t.off, pos));
                }
            }
        }
        // on its own since the curves either side of it were deleted
        let left = g
            .iter()
            .all(|&k| drawn.geometry[ties[k].off].geometry.is_dot());
        ok &= match ends[..] {
            [] => left,
            [_] => true,
            [a, b] => a.0 != b.0,
            _ => false,
        };
        if ok {
            out.push(Corner {
                dots: g.iter().map(|&k| ties[k].off).collect(),
                ends,
            });
        } else {
            bad.extend(g.iter().map(|&k| ties[k].relation));
        }
    }
    if bad.is_empty() { Ok(out) } else { Err(bad) }
}

fn dots(corners: &[Corner]) -> Vec<usize> {
    let mut out: Vec<usize> = corners.iter().flat_map(|c| c.dots.clone()).collect();
    out.sort_unstable();
    out
}

/// The rounds absorbed as `s` is drawn.
fn drawn_dots(s: &SketchState) -> Vec<usize> {
    (0..s.geometry.len())
        .filter(|&i| s.geometry[i].geometry.is_dot())
        .collect()
}

/// Each round of `corners` made a dot, and each dot that is in none of them a
/// round again, as its source and its distance make it.
fn seed(s: &mut SketchState, corners: &[Corner]) {
    let ties = ties(s);
    let absorbed = dots(corners);
    for t in &ties {
        let was = s.geometry[t.off].geometry.clone();
        let gone = absorbed.contains(&t.off);
        if t.corner || !(gone || was.is_dot()) {
            continue;
        }
        let Some(Geometry::Arc {
            center,
            start_angle,
            end_angle,
            ..
        }) = curve(s, t.source).cloned()
        else {
            continue;
        };
        let (at, r) = if !gone {
            let r = radius(s, &ties, GeoId(t.off as i32), ties.len());
            (center, r.unwrap_or(LEAST))
        } else {
            let at = match &was {
                Geometry::Arc { center, .. } if was.is_dot() => Some(*center),
                _ => corners
                    .iter()
                    .find(|c| c.dots.contains(&t.off))
                    .and_then(|c| c.ends.first())
                    .and_then(|&(c, pos)| end_of(&s.geometry[c].geometry, pos)),
            };
            (at.unwrap_or(center), 0.0)
        };
        s.geometry[t.off].geometry = Geometry::Arc {
            center: at,
            radius: r,
            start_angle,
            end_angle,
        };
    }
}

/// The solver's input with the rounds of `corners` absorbed.
fn input(s: &SketchState, keys: Option<&[u64]>, corners: &[Corner]) -> Input {
    let mut input = input_of(s, keys);
    if corners.is_empty() {
        return input;
    }
    let dot = |r: &Ref| match r.target {
        Target::Curve(c) => corners.iter().position(|k| k.dots.contains(&c)),
        _ => None,
    };
    // the corner a point is: a dot's, or an end's that meets there
    let at = |r: &Ref| {
        dot(r).or_else(|| match r.target {
            Target::Curve(c) => corners.iter().position(|k| k.ends.contains(&(c, r.pos))),
            _ => None,
        })
    };
    for (c, r) in s.constraints.iter().zip(&mut input.relations) {
        if !r.active {
            continue;
        }
        if c.kind == ConstraintKind::Offset {
            r.absorbed = c.first.pos == PointPos::None && r.second.as_ref().and_then(dot).is_some();
            continue;
        }
        let meets = |r: &Ref, on: &Ref| match (at(r), on.target) {
            (Some(k), Target::Curve(c)) => corners[k].ends.iter().any(|e| e.0 == c),
            _ => false,
        };
        held(r, &dot, &at, &meets);
    }
    for k in corners {
        let Some(&(c0, p0)) = k.ends.first() else {
            // nothing to be a corner of: it stays where it is
            for &d in &k.dots {
                input.curves[d].external = true;
            }
            continue;
        };
        let first = Ref {
            target: Target::Curve(c0),
            pos: p0,
        };
        let others = k.ends[1..]
            .iter()
            .copied()
            .chain(k.dots.iter().map(|&d| (d, PointPos::Mid)));
        for (c, pos) in others {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (
                "absorbed",
                input.curves[c0].key,
                p0,
                input.curves[c].key,
                pos,
            )
                .hash(&mut h);
            input.relations.push(RelationIn {
                key: h.finish(),
                kind: ConstraintKind::Coincident,
                first,
                second: Some(Ref {
                    target: Target::Curve(c),
                    pos,
                }),
                third: None,
                value: None,
                driving: true,
                active: true,
                internal: true,
                absorbed: k.ends.len() == 1,
            });
        }
    }
    input
}

/// A relation as it holds while a round it names is absorbed (the module's
/// notes): on the corner, through it, or waiting.
fn held(
    r: &mut RelationIn,
    dot: &dyn Fn(&Ref) -> Option<usize>,
    at: &dyn Fn(&Ref) -> Option<usize>,
    meets: &dyn Fn(&Ref, &Ref) -> bool,
) {
    use ConstraintKind as K;
    let edge = |r: &Ref| r.pos == PointPos::None;
    let named = [Some(r.first), r.second, r.third];
    if named.iter().flatten().any(|x| dot(x).is_some()) {
        let mid = |x: Ref| match dot(&x) {
            Some(_) => Ref {
                pos: PointPos::Mid,
                ..x
            },
            None => x,
        };
        match (r.kind, r.second, r.third) {
            // by an end, an edge touched there, or two edges that touch: what
            // is left of any of them is that the corner is on the other
            (
                K::PointOnCurve | K::Tangent | K::Curvature | K::Flow | K::Perpendicular,
                Some(s),
                None,
            ) => {
                let (d, other) = if dot(&r.first).is_some() {
                    (r.first, s)
                } else {
                    (s, r.first)
                };
                r.first = mid(d);
                r.second = Some(mid(other));
                r.kind = if edge(&other) && dot(&other).is_none() {
                    K::PointOnCurve
                } else {
                    K::Coincident
                };
            }
            // its own two ends either side of a line
            (K::Symmetric, Some(s), Some(t)) if dot(&r.first).is_some() && dot(&s).is_some() => {
                if r.first.target == s.target && edge(&t) && dot(&t).is_none() {
                    r.kind = K::PointOnCurve;
                    r.first = mid(r.first);
                    r.second = Some(t);
                    r.third = None;
                } else {
                    r.active = false;
                }
            }
            (K::Concentric, ..) => {}
            // a distance to its rim is to the corner; its own length waits
            (K::Distance, Some(_), _) => {}
            (
                K::Coincident
                | K::Horizontal
                | K::Vertical
                | K::DistanceX
                | K::DistanceY
                | K::Diameter
                | K::Symmetric
                | K::Midpoint,
                ..,
            ) if !named.iter().flatten().any(|x| edge(x) && dot(x).is_some()) => {
                r.first = mid(r.first);
                r.second = r.second.map(mid);
                r.third = r.third.map(mid);
            }
            _ => r.active = false,
        }
    }
    // what would hold a corner to itself
    let here = at(&r.first).zip(r.second.as_ref().and_then(at));
    let itself = match r.kind {
        K::Coincident
        | K::Horizontal
        | K::Vertical
        | K::Distance
        | K::DistanceX
        | K::DistanceY
        | K::Concentric => here.is_some_and(|(a, b)| a == b),
        K::PointOnCurve => r.second.as_ref().is_some_and(|s| meets(&r.first, s)),
        _ => false,
    };
    if itself {
        r.active = false;
    }
}

/// A solution into the state, the rounds of `corners` dots to the bit.
fn take(s: &mut SketchState, out: &Solution, corners: &[Corner]) {
    write(s, out);
    let gone = dots(corners);
    for &i in &gone {
        if let Geometry::Arc { radius, .. } = &mut s.geometry[i].geometry {
            *radius = 0.0;
        }
    }
    s.solve
        .free
        .retain(|r| r.geo.0 < 0 || !gone.contains(&(r.geo.0 as usize)));
}

fn once(
    solver: &mut Solver,
    s: &mut SketchState,
    keys: Option<&[u64]>,
    how: &How,
    corners: &[Corner],
) {
    let input = input(s, keys, corners);
    let out = match how {
        How::Solve => solver.solve(&input),
        How::Relate { added, picks } => solver.relate(&input, added, picks),
        How::Drag(d) => solver.drag(&input, d),
    };
    take(s, &out, corners);
}

/// The offsets put where their sources and distances have them, everything
/// else held where it is: whether they have the corners of `corners`, `s` then
/// with them there, the rounds that come back, and what is attached to any of
/// them following. An end no corner or round is at stays as far along its
/// curve as it was: what holds it is for the sketch's own solve.
fn crossed(s: &mut SketchState, corners: &[Corner], drawn: &SketchState) -> bool {
    let own = s.constraints.len();
    let ties = ties(s);
    let back: Vec<usize> = drawn_dots(drawn)
        .into_iter()
        .filter(|i| !s.geometry[*i].geometry.is_dot())
        .collect();
    let offs: Vec<usize> = ties.iter().map(|t| t.off).collect();
    let is = |t: Target, of: &[usize]| matches!(t, Target::Curve(c) if of.contains(&c));
    let names = |r: &RelationIn| [Some(r.first), r.second, r.third].into_iter().flatten();
    let given = input(s, None, corners);
    let mut offsets = given.clone();
    for (i, c) in offsets.curves.iter_mut().enumerate() {
        c.external |= !offs.contains(&i);
    }
    for (i, r) in offsets.relations.iter_mut().enumerate() {
        r.active &=
            r.kind == ConstraintKind::Offset || i >= own && names(r).all(|x| is(x.target, &offs));
    }
    let out = Solver::new().solve(&offsets);
    let mut now = s.clone();
    take(&mut now, &out, corners);
    if !solved(out.status) || !met(&now, corners, drawn) {
        return false;
    }
    let at_dot = |c: usize, pos: PointPos| {
        end_of(&drawn.geometry[c].geometry, pos).is_some_and(|p| {
            back.iter().any(|&b| {
                end_of(&drawn.geometry[b].geometry, PointPos::Start).is_some_and(|q| near(p, q))
            })
        })
    };
    for t in &ties {
        let was = s.geometry[t.off].geometry.clone();
        let to = now.geometry[t.off].geometry.clone();
        // an end at a corner, or that met a round now back
        let placed = ENDS.map(|p| {
            corners.iter().any(|k| k.ends.contains(&(t.off, p))) || !t.corner && at_dot(t.off, p)
        });
        if was.is_dot() || back.contains(&t.off) {
            s.geometry[t.off].geometry = to;
            continue;
        }
        let there = ENDS.iter().all(|&p| {
            end_of(&was, p)
                .zip(end_of(&to, p))
                .is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9)
        });
        let cut = matches!(to, Geometry::Line { .. } | Geometry::Arc { .. });
        // already there, not to be moved by a rounding; or not the corners' to
        // move
        if there || t.corner || !cut && !placed.contains(&true) {
            continue;
        }
        s.geometry[t.off].geometry = to;
        for (pos, placed) in ENDS.into_iter().zip(placed) {
            if !placed {
                keep_far(&mut s.geometry[t.off].geometry, &was, pos);
            }
        }
    }
    // what is attached follows: the offsets and their sources held
    let held: Vec<usize> = (0..s.geometry.len() + s.external.len())
        .filter(|i| offs.contains(i) || ties.iter().any(|t| is(crate::target(s, t.source), &[*i])))
        .collect();
    let mut rest = input(s, None, corners);
    for &i in &held {
        rest.curves[i].external = true;
    }
    for r in &mut rest.relations {
        r.active &= names(r).any(|x| match x.target {
            Target::Curve(c) => !rest.curves[c].external,
            _ => false,
        });
    }
    let attached = |r: &RelationIn| names(r).any(|x| is(x.target, &offs));
    if rest.relations.iter().any(|r| r.active && attached(r)) {
        let out = Solver::new().solve(&rest);
        if solved(out.status) {
            for (i, (item, g)) in s.geometry.iter_mut().zip(&out.geometry).enumerate() {
                if !held.contains(&i) {
                    item.geometry = g.clone();
                }
            }
        }
    }
    true
}

/// `now`'s end `far` as far along as `was` had it.
fn keep_far(now: &mut Geometry, was: &Geometry, far: PointPos) {
    let Some(p) = end_of(was, far) else { return };
    match (now, was) {
        (Geometry::Line { start, end }, _) => {
            let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
            let l2 = dx * dx + dy * dy;
            let t = ((p[0] - start[0]) * dx + (p[1] - start[1]) * dy) / l2;
            let q = [start[0] + t * dx, start[1] + t * dy];
            let runs = if far == PointPos::End { t } else { 1.0 - t };
            if runs.is_finite() && runs > 1e-6 {
                *(if far == PointPos::End { end } else { start }) = q;
            }
        }
        (
            Geometry::Arc {
                start_angle,
                end_angle,
                ..
            },
            Geometry::Arc {
                start_angle: a,
                end_angle: b,
                ..
            },
        ) => {
            let (s, e) = if far == PointPos::End {
                (*start_angle, *b)
            } else {
                (*a, *end_angle)
            };
            let span = (e - s).rem_euclid(TAU);
            if span > 1e-6 && span < TAU - 1e-6 {
                *start_angle = s;
                *end_angle = s + span;
            }
        }
        _ => {}
    }
}

/// Whether every corner of `corners` is one: the ends that meet there do,
/// each on its source's offset beside the source itself (cut back, not
/// carried on past it), and no curve turned round.
fn met(s: &SketchState, corners: &[Corner], drawn: &SketchState) -> bool {
    let ties = ties(s);
    corners.iter().all(|k| {
        let at: Vec<_> = k
            .ends
            .iter()
            .map(|&(c, pos)| end_of(&s.geometry[c].geometry, pos))
            .collect();
        let together = at
            .windows(2)
            .all(|w| w[0].zip(w[1]).is_some_and(|(a, b)| near(a, b)));
        together
            && k.ends.iter().zip(&at).all(|(&(c, _), p)| {
                let Some(t) = ties.iter().find(|t| t.off == c) else {
                    return false;
                };
                match (p, curve(s, t.source)) {
                    (Some(p), Some(source)) => {
                        beside(source, *p, t.d)
                            && runs_on(
                                source,
                                &s.geometry[c].geometry,
                                &drawn.geometry[c].geometry,
                                curve(drawn, t.source).unwrap_or(source),
                            )
                    }
                    _ => false,
                }
            })
    })
}

/// Whether `p` is `d` from `source` square to it, between its ends.
fn beside(source: &Geometry, p: [f64; 2], d: f64) -> bool {
    match source {
        Geometry::Line { start, end } => {
            let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
            let l = dx.hypot(dy);
            let (px, py) = (p[0] - start[0], p[1] - start[1]);
            let along = (px * dx + py * dy) / l;
            let off = (dx * py - dy * px) / l;
            along > -TOUCH && along < l + TOUCH && (off - d).abs() < TOUCH
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let (x, y) = (p[0] - center[0], p[1] - center[1]);
            let r = x.hypot(y);
            let slack = TOUCH / r.max(TOUCH);
            let span = end_angle - start_angle;
            let a = (y.atan2(x) - start_angle + slack).rem_euclid(TAU) - slack;
            (r - (radius - d)).abs() < TOUCH && a < span + slack
        }
        Geometry::BSpline { .. } => {
            let Some((q, _)) = on_spline(source, p) else {
                return false;
            };
            // the offset is its fit, near to it
            let far = (q[0] - p[0]).hypot(q[1] - p[1]);
            (far - d.abs()).abs() < TOUCH.max(1e-3 * d.abs())
        }
        Geometry::EllipticalArc { .. } | Geometry::Ellipse { .. } => true,
        _ => false,
    }
}

/// The point of B-spline `g` nearest `p`, and its parameter.
fn on_spline(g: &Geometry, p: [f64; 2]) -> Option<([f64; 2], f64)> {
    let sys = crate::build::build(&Input {
        curves: vec![crate::build::CurveIn {
            key: 0,
            geometry: g.clone(),
            external: true,
        }],
        ..Input::default()
    });
    let u = spline_closest(&sys.curves, 0, p);
    let q = sys
        .curves
        .spline_point(0, u, &mut Plain(&sys.curves.values));
    u.is_finite().then_some((q, u))
}

/// Whether the offset `now` of `source` runs the way it did (`was`, of
/// `then`): a corner past its other end turns it round.
fn runs_on(source: &Geometry, now: &Geometry, was: &Geometry, then: &Geometry) -> bool {
    let way = |source: &Geometry, off: &Geometry| -> Option<f64> {
        let (a, b) = (end_of(off, PointPos::Start)?, end_of(off, PointPos::End)?);
        Some(match (source, off) {
            (Geometry::Line { start, end }, Geometry::Line { .. }) => {
                (end[0] - start[0]) * (b[0] - a[0]) + (end[1] - start[1]) * (b[1] - a[1])
            }
            // an arc turned round has most of a turn to go
            (
                Geometry::Arc {
                    start_angle,
                    end_angle,
                    ..
                },
                Geometry::Arc {
                    start_angle: s,
                    end_angle: e,
                    ..
                },
            ) => end_angle - start_angle + 1e-6 - (e - s),
            (Geometry::BSpline { .. }, Geometry::BSpline { .. }) => {
                on_spline(source, b)?.1 - on_spline(source, a)?.1
            }
            _ => 1.0,
        })
    };
    let line = matches!(source, Geometry::Line { .. });
    way(source, now).is_some_and(|w| {
        if line {
            // a line's offset can be drawn either way
            way(then, was).is_none_or(|v| v * w > 0.0)
        } else {
            w > 0.0
        }
    })
}

fn solved(s: SolveStatus) -> bool {
    matches!(
        s,
        SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
    )
}

/// How an attempt came out.
#[derive(PartialEq)]
enum Came {
    /// The sketch is as it should be.
    Good,
    /// The rounds have no corner to be absorbed at.
    NoCorner,
    /// It does not solve, or comes to other rounds than it was solved with.
    Other,
}

fn attempt(
    solver: &mut Solver,
    s: &mut SketchState,
    keys: Option<&[u64]>,
    how: &How,
    corners: &[Corner],
    drawn: &SketchState,
) -> Came {
    seed(s, corners);
    let dragged = matches!(how, How::Drag(_));
    // a drag's corners are there already, or it is taken again; and with
    // nothing absorbed and nothing back it is any sketch
    let same = dots(corners) == drawn_dots(drawn);
    let nothing = same && (dragged || corners.is_empty());
    if !nothing && !crossed(s, corners, drawn) {
        return Came::NoCorner;
    }
    let from = s.clone();
    once(solver, s, keys, how, corners);
    let same = corners_of(s, &from).is_ok_and(|c| dots(&c) == dots(corners));
    // a drag keeps the verdict it began with
    if same && (dragged || solved(s.solve.status)) && met(s, corners, drawn) {
        Came::Good
    } else {
        Came::Other
    }
}

/// The sketch solved without its offsets: the sources where the rest of it
/// puts them, the offsets as drawn.
fn sources(was: &SketchState, keys: Option<&[u64]>) -> SketchState {
    let mut s = was.clone();
    let offs: Vec<usize> = ties(was).iter().map(|t| t.off).collect();
    let gone = drawn_dots(was);
    let mut input = input_of(was, keys);
    for &d in &gone {
        input.curves[d].external = true;
    }
    for r in &mut input.relations {
        let names = |x: Ref| matches!(x.target, Target::Curve(c) if gone.contains(&c));
        r.active &= r.kind != ConstraintKind::Offset
            && ![Some(r.first), r.second, r.third]
                .into_iter()
                .flatten()
                .any(names);
    }
    let out = Solver::new().solve(&input);
    write(&mut s, &out);
    for i in offs {
        s.geometry[i] = was.geometry[i].clone();
    }
    s
}

/// The sketch solved, related or dragged, its offsets' rounds absorbed where
/// the distance uses them up and back where it does not.
pub(crate) fn run(solver: &mut Solver, s: &mut SketchState, keys: Option<&[u64]>, how: &How) {
    if !ties(s).iter().any(|t| round(s, t)) {
        return once(solver, s, keys, how, &[]);
    }
    let was = s.clone();
    let dragged = matches!(how, How::Drag(_));
    // with the sources as they are
    let now = corners_of(&was, &was);
    let mut came = Came::NoCorner;
    if let Ok(corners) = &now {
        came = attempt(solver, s, keys, how, corners, &was);
        if came == Came::Good {
            return;
        }
    }
    // with the sources where the change puts them
    let mut next = if dragged && now.is_ok() {
        let mut to = s.clone();
        for t in ties(&was) {
            to.geometry[t.off] = was.geometry[t.off].clone();
        }
        to
    } else {
        sources(&was, keys)
    };
    let then = if dragged || solved(next.solve.status) {
        corners_of(&next, &was)
    } else {
        Err(vec![])
    };
    if let Ok(corners) = &then
        && (dragged || now.as_ref().is_ok_and(|n| !n.is_empty()) || !corners.is_empty())
    {
        let solve = attempt(solver, &mut next, keys, &How::Solve, corners, &was);
        if solve == Came::Good {
            *s = next;
            return;
        }
        if solve == Came::NoCorner {
            came = Came::NoCorner;
        }
    }
    if dragged {
        // no further than it can go
        *s = was;
        return;
    }
    // what does not solve for a reason of its own says so, as any sketch
    let plain = drawn_dots(&was).is_empty();
    if plain
        && came == Came::Other
        && !solved(s.solve.status)
        && now.as_ref().is_ok_and(Vec::is_empty)
    {
        return;
    }
    if let (Ok(corners), Came::Other) = (&now, &came)
        && !solved(s.solve.status)
    {
        if dots(corners) != drawn_dots(&was) {
            s.geometry = was.geometry;
            s.entities = was.entities;
        }
        return;
    }
    let mut named = now
        .err()
        .or(then.err())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            let ties = ties(&was);
            used_up(&was, &ties)
                .into_iter()
                .chain(used_up(&next, &ties))
                .map(|k| ties[k].relation)
                .collect()
        });
    named.sort_unstable();
    named.dedup();
    *s = was;
    refuse(s, &named);
}

/// The sketch as drawn, the relations at `named` conflicting.
fn refuse(s: &mut SketchState, named: &[usize]) {
    s.solve.status = SolveStatus::Conflicting;
    s.solve.dof = -1;
    s.solve.conflicting = named.iter().map(|&i| s.constraints[i].id).collect();
    s.solve.redundant.clear();
    s.solve.partially_redundant.clear();
    s.solve.malformed.clear();
    s.solve.message = None;
    s.solve.free = Vec::<GeoRef>::new();
}
