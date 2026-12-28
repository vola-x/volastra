//! Surfaces across chains of curves on Velarium: what Velar's
//! joins, a surface Loft and a Boundary share, so each tool is the same three
//! steps. Its picks fall into chains ([`chains_of`], several edges treated as
//! one curve); each chain is sampled with the face beside it, the face chosen
//! where an edge has two ([`choose_faces`]) so Tangent is never dropped on a
//! solid's edge; Velarium's skin is made into faces and what each pick came to
//! is said ([`Met`]) for the app to show under its row.

use crate::bodies::naming_failure;
use crate::extrude::Profile;
use crate::resolve::{Cx, Refusal, refusals};
use crate::sketch::Plane;
use crate::surface::{Contact, Given, Meeting, Rows, failure, given_edge, with_rims};
use cad_model::BuildError;
use cad_occt::fills::{self, EdgeFacts, SideAsk};
use cad_occt::sweeps::sub_shapes;
use cad_occt::{Cancel, Kind, Shape};
use cad_topo::{NamedShape, name};
use cad_words::features::skinned as words;
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// How far a skin runs on from its ends, a tool's say beside its picks.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkinOpts {
    #[serde(default = "one")]
    pub start_tension: f64,
    #[serde(default = "one")]
    pub end_tension: f64,
}

fn one() -> f64 {
    1.0
}

impl Default for SkinOpts {
    fn default() -> Self {
        Self {
            start_tension: 1.0,
            end_tension: 1.0,
        }
    }
}

/// Each side's points at the least (`velarium.SAMPLES`).
const SAMPLES: f64 = 129.0;
/// Points over the whole of what it was given, shared among the edges by
/// length (`velarium.DENSITY`).
const DENSITY: f64 = 1536.0;
/// Degrees a joint turns, or the faces beside it differ, to be a corner of
/// its chain (as Velarium's `skin` reads them).
pub(crate) const CORNER: f64 = 8.0;

/// What a build came to at one pick, for its row in the panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Met {
    /// How it was asked to meet what lies beside it.
    pub asked: Contact,
    /// It runs on from the row before it as one curve.
    pub joined: bool,
    /// How far the surface's edge strays from it, mm.
    pub gap: f64,
    /// How far the surface turns from the face beside it, degrees.
    pub angle: Option<f64>,
    /// How far the surface's bend across it strays from the face's, 1/mm.
    pub curvature: Option<f64>,
    /// It was asked Tangent or Curvature and has no face beside it to meet.
    pub no_face: bool,
    /// It lies between the ends: passed through, nothing more.
    pub between: bool,
    /// Which curve of its box it is part of: rows of one number are one curve
    /// (a section of a skin, a side of a fill, a curve of a network).
    pub section: Option<u32>,
    /// How far a fill runs free from its end to the next edge, mm, where the
    /// edges leave a gap: a side missing, or a chain left open.
    pub free: Option<f64>,
    /// It is of an end of the surface that has a tension, said of one row an
    /// end.
    pub end: Option<End>,
}

/// An end of a surface that has a tension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End {
    /// The surface's last end's (`end_tension`), else its first's.
    pub last: bool,
    /// Where its tension shows: none while the end is met in contact, which
    /// its tension does not change.
    pub pull: Option<Pull>,
    /// No face lies beside its curves, so it cannot be met in more.
    pub no_face: bool,
}

/// Where an end's tension shows ([`velarium::skin::Pull`]): an arrow from
/// `at` along `way`, unit, `reach` mm long at a tension of 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub at: [f64; 3],
    pub way: [f64; 3],
    pub reach: f64,
}

impl Met {
    /// This, a rim's first edge, with what another of its edges came to: what it
    /// asked and where it sits are the first's, how far it strayed the worst's.
    fn with_piece(&mut self, piece: &Met) {
        let worst = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        self.gap = self.gap.max(piece.gap);
        self.angle = worst(self.angle, piece.angle);
        self.curvature = worst(self.curvature, piece.curvature);
        self.no_face |= piece.no_face;
        self.free = worst(self.free, piece.free);
        self.end = self.end.or(piece.end);
    }
}

/// What each pick came to, from what each row did (`surface::Rows`): the panel
/// has one row a pick, so a rim a seam splits says one thing, and the rows below
/// it keep their own.
pub(crate) fn per_pick(met: Vec<Met>, pick: &[usize]) -> Vec<Met> {
    let mut out: Vec<Met> = Vec::with_capacity(met.len());
    for (m, &k) in met.into_iter().zip(pick) {
        match out.get_mut(k) {
            Some(whole) => whole.with_piece(&m),
            None => out.push(m),
        }
    }
    out
}

/// Edges joined end to end, by their places in what was given: each with
/// whether it runs against its own parameter; whether it comes back round.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Chain {
    pub rows: Vec<(usize, bool)>,
    pub closed: bool,
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// How near two ends must lie to meet: a thousandth of the longest edge, of a
/// millimetre at the least, whatever a sketch's solver or an import left
/// between them (a joint held to a millionth refused edges anyone would call
/// touching).
fn reach_of(facts: &[EdgeFacts]) -> f64 {
    1e-3 * facts.iter().map(|f| f.length).fold(1.0f64, f64::max)
}

/// What was said of rows `a` and `b` of a box, which reads down as curves one
/// after another (`Meeting::joined`): apart where a row from the one after the
/// first down to the second starts a curve of its own; one curve where each of
/// those says it runs on from the one above, whichever end of the curve it
/// touches; else nothing was said, and how they meet decides.
pub(crate) fn said_of(joined: &[Option<bool>], a: usize, b: usize) -> Option<bool> {
    let (lo, hi) = (a.min(b), a.max(b));
    let between = joined.get(lo + 1..=hi)?;
    if between.contains(&Some(false)) {
        Some(false)
    } else if !between.is_empty() && between.iter().all(|j| *j == Some(true)) {
        Some(true)
    } else {
        None
    }
}

/// The pairs of rows in `range` a row said to start a curve of its own keeps
/// apart: it divides those above it from itself and those below, as the panel
/// draws them, even where the two either side of it are not the two that touch.
fn rows_apart(joined: &[Option<bool>], range: std::ops::Range<usize>) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for i in range.clone().filter(|i| *i > range.start) {
        if joined[i] == Some(false) {
            for above in range.start..i {
                for below in i..range.end {
                    out.push((below, above));
                }
            }
        }
    }
    out
}

/// The curves a box's rows fall into, as [`chains_of`] but for what someone
/// picked, so it does not guess: what was said of them holds (`joined`, one to a
/// row; `more_apart`, a corner of a network, unless said otherwise), and where
/// three or more meet at a point none is joined there unless said, for which two
/// run on is theirs to say.
pub(crate) fn curves_of(
    facts: &[EdgeFacts],
    joined: &[Option<bool>],
    more_apart: &[(usize, usize)],
) -> Vec<Chain> {
    let mut apart = rows_apart(joined, 0..joined.len().min(facts.len()));
    apart.extend(
        more_apart
            .iter()
            .filter(|(a, b)| said_of(joined, *a, *b) != Some(true)),
    );
    walk(facts, &apart, Some(joined))
}

/// The chains `facts` fall into, in the order of the first edge of each; edges
/// of no length left out, and two rows `apart` never joined. What lies in one
/// loop or run however it meets, nobody having picked it so: [`curves_of`] reads
/// picks.
pub(crate) fn chains_of(facts: &[EdgeFacts], apart: &[(usize, usize)]) -> Vec<Chain> {
    walk(facts, apart, None)
}

fn walk(
    facts: &[EdgeFacts],
    apart: &[(usize, usize)],
    picked: Option<&[Option<bool>]>,
) -> Vec<Chain> {
    let reach = reach_of(facts);
    let apart: std::collections::HashSet<(usize, usize)> = apart.iter().copied().collect();
    let mut left: std::collections::BTreeSet<usize> = (0..facts.len())
        .filter(|&i| facts[i].length > 1e-9)
        .collect();
    let ends = |i: usize| (facts[i].start, facts[i].end);
    let forbidden = |a: usize, b: usize| apart.contains(&(a, b)) || apart.contains(&(b, a));
    let mut out = vec![];
    while let Some(&first) = left.iter().next() {
        left.remove(&first);
        let mut run: Vec<(usize, bool)> = vec![(first, false)];
        let tail = |run: &[(usize, bool)]| {
            let (i, against) = run[run.len() - 1];
            if against { ends(i).0 } else { ends(i).1 }
        };
        let head = |run: &[(usize, bool)]| {
            let (i, against) = run[0];
            if against { ends(i).1 } else { ends(i).0 }
        };
        let meeting = |left: &std::collections::BTreeSet<usize>,
                       run: &[(usize, bool)],
                       p: [f64; 3],
                       from: usize|
         -> Option<(usize, bool)> {
            let touches = |j: usize| {
                dist(ends(j).0, p).min(dist(ends(j).1, p)) <= reach && facts[j].length > 1e-9
            };
            // picks: a fork is theirs to settle. Those a run has passed do not
            // count; those in another curve already do.
            if let Some(joined) = picked {
                let said = |j: &usize| said_of(joined, from, *j) == Some(true);
                let others = (0..facts.len()).filter(|&j| {
                    j != from
                        && touches(j)
                        && !forbidden(from, j)
                        && !run.iter().any(|(r, _)| *r == j)
                });
                if others.clone().count() > 1 && !others.clone().any(|j| said(&j)) {
                    return None;
                }
            }
            let said_only = picked.is_some_and(|joined| {
                left.iter()
                    .any(|j| touches(*j) && said_of(joined, from, *j) == Some(true))
            });
            let mut best: Option<(f64, usize, bool)> = None;
            for &j in left {
                if forbidden(from, j) {
                    continue;
                }
                if said_only && picked.is_some_and(|x| said_of(x, from, j) != Some(true)) {
                    continue;
                }
                for (at_start, q) in [(true, ends(j).0), (false, ends(j).1)] {
                    let d = dist(q, p);
                    if d <= reach && best.is_none_or(|b| d < b.0) {
                        best = Some((d, j, at_start));
                    }
                }
            }
            best.map(|(_, j, s)| (j, s))
        };
        let shut = |run: &[(usize, bool)]| dist(head(run), tail(run)) <= reach;
        while !shut(&run) {
            let Some((j, at_start)) = meeting(&left, &run, tail(&run), run[run.len() - 1].0) else {
                break;
            };
            left.remove(&j);
            run.push((j, !at_start));
        }
        while !shut(&run) {
            let Some((j, at_start)) = meeting(&left, &run, head(&run), run[0].0) else {
                break;
            };
            left.remove(&j);
            run.insert(0, (j, at_start));
        }
        let closed = shut(&run);
        out.push(Chain { rows: run, closed });
    }
    out
}

/// The facts of what was given.
pub(crate) fn facts_of(given: &[Given]) -> Result<Vec<EdgeFacts>, BuildError> {
    let shapes: Vec<&Shape> = given.iter().map(|g| &g.edge.shape).collect();
    fills::edge_facts(&shapes).map_err(|e| failure(e, words::ITS_CURVES_CANNOT_BE_READ))
}

/// An edge with two faces beside it (a solid's) takes the one the surface
/// leaves away from, as what lies across says, or the other where it is asked
/// (`other_face`): Tangent on a solid's edge never quietly touches.
pub(crate) fn choose_faces(
    given: &mut [Given],
    facts: &[EdgeFacts],
    asks: &[(Contact, bool)],
) -> Result<(), BuildError> {
    // towards the middle of it all: what lies across any edge
    let mut towards = [0.0; 3];
    for f in facts {
        for (t, a) in towards.iter_mut().zip(f.along[4]) {
            *t += a / facts.len().max(1) as f64;
        }
    }
    for (i, g) in given.iter_mut().enumerate() {
        let Some((a, b)) = g.two.clone() else {
            if asks[i].1 && g.face.is_some() {
                // one face: no other to take
            }
            continue;
        };
        let ask = SideAsk {
            face: Some(0),
            order: 1,
            against: false,
            count: 3,
        };
        let way_of = |face: &Shape| -> Result<f64, BuildError> {
            let s = fills::velar_sides(&[&g.edge.shape], &[face], &[ask])
                .map_err(|e| failure(e, words::ITS_CURVES_CANNOT_BE_READ))?;
            let side = &s[0];
            let (p, into) = (side.points[1], side.beside[1]);
            Ok((towards[0] - p[0]) * into[0]
                + (towards[1] - p[1]) * into[1]
                + (towards[2] - p[2]) * into[2])
        };
        // the face whose way in points furthest from where the surface goes
        let chosen = if way_of(&a)? <= way_of(&b)? {
            (a, b)
        } else {
            (b, a)
        };
        g.face = Some(if asks[i].1 { chosen.1 } else { chosen.0 });
    }
    Ok(())
}

/// Each joint of a chain: is it a corner, as Velarium would read it? `(row
/// before, row after, corner)`. A joint the rows said something of ([`said_of`])
/// goes as they say.
pub(crate) fn joints_of(
    chain: &Chain,
    tips: &[Tips],
    joined: &[Option<bool>],
) -> Vec<(usize, usize, bool)> {
    let n = chain.rows.len();
    let count = if chain.closed { n } else { n.saturating_sub(1) };
    let mut out = vec![];
    if n < 2 {
        return out;
    }
    for k in 0..count {
        let (a, a_against) = chain.rows[k];
        let (b, b_against) = chain.rows[(k + 1) % n];
        let leave = if a_against {
            tips[a].start_way * -1.0
        } else {
            tips[a].end_way
        };
        let enter = if b_against {
            tips[b].end_way * -1.0
        } else {
            tips[b].start_way
        };
        let turn = leave.angle_between(enter).to_degrees();
        let faces = {
            let na = if a_against {
                tips[a].start_normal
            } else {
                tips[a].end_normal
            };
            let nb = if b_against {
                tips[b].end_normal
            } else {
                tips[b].start_normal
            };
            match (na, nb) {
                (Some(p), Some(q)) => {
                    let d = p.angle_between(q).to_degrees();
                    d.min(180.0 - d)
                }
                _ => 0.0,
            }
        };
        let corner = match said_of(joined, a, b) {
            Some(j) => !j,
            None => turn.max(faces) > CORNER,
        };
        out.push((a, b, corner));
    }
    out
}

/// An edge's two ends as a joint reads them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tips {
    pub start_way: DVec3,
    pub end_way: DVec3,
    pub start_normal: Option<DVec3>,
    pub end_normal: Option<DVec3>,
}

fn v3(p: [f64; 3]) -> DVec3 {
    DVec3::new(p[0], p[1], p[2])
}

/// What a joint needs of each edge: which way it runs at its ends, and the
/// face beside it there.
pub(crate) fn tips_of(given: &[Given]) -> Result<Vec<Tips>, BuildError> {
    let mut faces: Vec<&Shape> = vec![];
    let mut asks = vec![];
    for g in given {
        let face = g.face.as_ref().map(|f| {
            faces.push(f);
            (faces.len() - 1) as u32
        });
        asks.push(SideAsk {
            face,
            order: 1,
            against: false,
            count: 33,
        });
    }
    let shapes: Vec<&Shape> = given.iter().map(|g| &g.edge.shape).collect();
    let sampled = fills::velar_sides(&shapes, &faces, &asks)
        .map_err(|e| failure(e, words::ITS_CURVES_CANNOT_BE_READ))?;
    Ok(sampled
        .iter()
        .map(|s| {
            let n = s.points.len();
            let way = |a: [f64; 3], b: [f64; 3]| (v3(b) - v3(a)).normalize_or_zero();
            Tips {
                start_way: way(s.points[0], s.points[1]),
                end_way: way(s.points[n - 2], s.points[n - 1]),
                start_normal: s.normals.first().copied().map(v3),
                end_normal: s.normals.last().copied().map(v3),
            }
        })
        .collect())
}

/// Sampled as Velarium reads them: one [`velarium::Side`] an edge, its face
/// beside it where it is met in more than contact.
pub(crate) fn sides_of(
    given: &[Given],
    facts: &[EdgeFacts],
    rows: &[(usize, bool)],
    order_of: &dyn Fn(usize) -> u8,
) -> Result<Vec<velarium::Side>, BuildError> {
    let total: f64 = rows.iter().map(|(i, _)| facts[*i].length).sum();
    let mut faces: Vec<&Shape> = vec![];
    let mut asks = vec![];
    for &(i, against) in rows {
        let face = given[i].face.as_ref().map(|f| {
            faces.push(f);
            (faces.len() - 1) as u32
        });
        let count = SAMPLES.max((DENSITY * facts[i].length / total.max(1e-9)).ceil() + 1.0) as u32;
        asks.push(SideAsk {
            face,
            order: order_of(i),
            against,
            count,
        });
    }
    let shapes: Vec<&Shape> = rows.iter().map(|(i, _)| &given[*i].edge.shape).collect();
    let sampled = fills::velar_sides(&shapes, &faces, &asks)
        .map_err(|e| failure(e, words::ITS_CURVES_CANNOT_BE_READ))?;
    Ok(sampled
        .into_iter()
        .zip(&asks)
        .map(|(s, ask)| {
            let faced = ask.face.is_some();
            velarium::Side {
                points: s.points.iter().copied().map(v3).collect(),
                normals: faced.then(|| s.normals.iter().copied().map(v3).collect()),
                beside: faced.then(|| s.beside.iter().copied().map(v3).collect()),
                curvature: (faced && ask.order >= 2).then(|| s.forms.clone()),
                params: Some(s.params),
                knots: (s.degree > 0).then_some(s.knots),
                degree: (s.degree > 0).then_some(s.degree as usize),
                contact: faced && ask.order == 0,
            }
        })
        .collect())
}

/// A guide curve as the points of it, end to end: the curves of a sketch or a
/// model's edges in a chain.
pub(crate) fn guide_points(shape: &Shape) -> Result<Vec<DVec3>, BuildError> {
    let count = shape.count(Kind::Edge);
    let mut edges = vec![];
    for i in 1..=count {
        let one = sub_shapes(shape, Kind::Edge, &[i])
            .map_err(|e| failure(e, words::A_GUIDE_CANNOT_BE_READ))?;
        edges.push(one.shape);
    }
    let refs: Vec<&Shape> = edges.iter().collect();
    let facts = fills::edge_facts(&refs).map_err(|e| failure(e, words::A_GUIDE_CANNOT_BE_READ))?;
    let chains = chains_of(&facts, &[]);
    let mut out: Vec<DVec3> = vec![];
    for chain in chains.iter().take(1) {
        for &(i, against) in &chain.rows {
            let n = (129.0f64).max(facts[i].length * 2.0).min(1024.0) as u32;
            let mut points = fills::edge_samples(&edges[i], n)
                .map_err(|e| failure(e, words::A_GUIDE_CANNOT_BE_READ))?;
            if against {
                points.reverse();
            }
            let skip = usize::from(!out.is_empty());
            out.extend(points.into_iter().skip(skip).map(v3));
        }
    }
    Ok(out)
}

/// The edges of `shape` each on its own, with their facts.
fn edges_with_facts(shape: &Shape) -> Result<(Vec<Shape>, Vec<EdgeFacts>), BuildError> {
    let mut edges = vec![];
    for i in 1..=shape.count(Kind::Edge) {
        let one = sub_shapes(shape, Kind::Edge, &[i])
            .map_err(|e| failure(e, words::A_CURVE_CANNOT_BE_READ))?;
        edges.push(one.shape);
    }
    let refs: Vec<&Shape> = edges.iter().collect();
    let facts = fills::edge_facts(&refs).map_err(|e| failure(e, words::A_CURVE_CANNOT_BE_READ))?;
    Ok((edges, facts))
}

/// Whether the edges of `shape` run end to end as one curve: a joined curve's, which a tool reads as one.
pub(crate) fn one_chain(shape: &Shape) -> bool {
    edges_with_facts(shape).is_ok_and(|(_, facts)| chains_of(&facts, &[]).len() == 1)
}

/// `n` points at the least along the edges of `shape` end to end, each edge
/// its share by length, and how long they are: a guide of one edge or of a
/// joined curve's several.
pub(crate) fn chain_samples(shape: &Shape, n: u32) -> Result<(Vec<DVec3>, f64), BuildError> {
    let (edges, facts) = edges_with_facts(shape)?;
    let total: f64 = facts.iter().map(|f| f.length).sum();
    let mut out: Vec<DVec3> = vec![];
    for chain in chains_of(&facts, &[]).iter().take(1) {
        for &(i, against) in &chain.rows {
            let share = facts[i].length / total.max(1e-12);
            let count = ((f64::from(n) * share).ceil() as u32).max(2);
            let mut points = fills::edge_samples(&edges[i], count)
                .map_err(|e| failure(e, words::A_GUIDE_CANNOT_BE_READ))?;
            if against {
                points.reverse();
            }
            let skip = usize::from(!out.is_empty());
            out.extend(points.into_iter().skip(skip).map(v3));
        }
    }
    Ok((out, total))
}

/// The guides a guide box's rows make, each its rows in their
/// order along it with whether it runs against the row's own way, the guides in
/// the order of the first row of each, as the panel numbers them. A row that is a
/// curve (`Some`, its edges end to end) runs on into another whose end it touches
/// where it carries on smoothly or its link said so, and a link said apart keeps
/// them apart, as a profile's rows go ([`curves_of`]); two that turn a corner
/// where they meet stay two unless linked, as two guides fanning out from one
/// place on a section must. A row that is no curve (a point, a whole sketch:
/// `None`) is a guide of its own, as the panel draws it.
pub(crate) fn guide_runs(
    rows: &[Option<&Shape>],
    joined: &[Option<bool>],
) -> Vec<Vec<(usize, bool)>> {
    // fewer than two curves: nothing to run on, each row a guide as it was
    if rows.iter().filter(|r| r.is_some()).count() < 2 {
        return (0..rows.len()).map(|k| vec![(k, false)]).collect();
    }
    let none = EdgeFacts {
        start: [0.0; 3],
        end: [0.0; 3],
        length: 0.0,
        along: [[0.0; 3]; 9],
    };
    let mut facts = vec![];
    let mut tips = vec![];
    for row in rows {
        let Some(shape) = row else {
            facts.push(none.clone());
            tips.push(Tips {
                start_way: DVec3::ZERO,
                end_way: DVec3::ZERO,
                start_normal: None,
                end_normal: None,
            });
            continue;
        };
        // its ends as its edges run end to end, which way it leaves each; one
        // that cannot be read so is a guide of its own, read as it always was
        let (points, length) = chain_samples(shape, 33).unwrap_or_default();
        let n = points.len();
        if n < 2 {
            facts.push(none.clone());
            tips.push(Tips {
                start_way: DVec3::ZERO,
                end_way: DVec3::ZERO,
                start_normal: None,
                end_normal: None,
            });
            continue;
        }
        let at = |p: DVec3| [p.x, p.y, p.z];
        facts.push(EdgeFacts {
            start: at(points[0]),
            end: at(points[n - 1]),
            length,
            along: [[0.0; 3]; 9],
        });
        tips.push(Tips {
            start_way: (points[1] - points[0]).normalize_or_zero(),
            end_way: (points[n - 1] - points[n - 2]).normalize_or_zero(),
            start_normal: None,
            end_normal: None,
        });
    }
    let joined: Vec<Option<bool>> = (0..rows.len())
        .map(|k| joined.get(k).copied().flatten())
        .collect();
    let corners = cornered(0..rows.len(), &facts, &tips);
    let mut runs: Vec<Vec<(usize, bool)>> = curves_of(&facts, &joined, &corners)
        .into_iter()
        .map(|c| c.rows)
        .collect();
    // what is no curve, or of no length, a guide of its own
    for k in 0..rows.len() {
        if !runs.iter().flatten().any(|(i, _)| *i == k) {
            runs.push(vec![(k, false)]);
        }
    }
    runs.sort_by_key(|r| r.iter().map(|(i, _)| *i).min().unwrap_or(usize::MAX));
    runs
}

/// What each guide row of a box came to, one a row in its order,
/// for its row in the panel: which guide it is part of (`section`, rows of one
/// number one guide), and whether it runs on from the row above it in that guide.
pub(crate) fn guide_mets(rows: usize, runs: &[Vec<(usize, bool)>]) -> Vec<Met> {
    let mut out = vec![Met::default(); rows];
    for (g, run) in runs.iter().enumerate() {
        for &(i, _) in run {
            if let Some(m) = out.get_mut(i) {
                m.section = Some(g as u32);
                m.joined = i > 0 && run.iter().any(|(j, _)| *j + 1 == i);
            }
        }
    }
    out
}

/// A guide of several rows as the points along it, each row read
/// as [`guide_points`] reads one and turned the way the guide runs, the joint
/// between two given once; one row is [`guide_points`]' own.
pub(crate) fn run_points(run: &[(Shape, bool)]) -> Result<Vec<DVec3>, BuildError> {
    let mut out: Vec<DVec3> = vec![];
    for (shape, against) in run {
        let mut points = guide_points(shape)?;
        if *against {
            points.reverse();
        }
        let skip = usize::from(!out.is_empty());
        out.extend(points.into_iter().skip(skip));
    }
    Ok(out)
}

/// `n` points at the least along a guide of several rows, each
/// row its share by length, read as [`chain_samples`] reads one and turned the
/// way the guide runs, and how long it is.
pub(crate) fn run_samples(run: &[(Shape, bool)], n: u32) -> Result<(Vec<DVec3>, f64), BuildError> {
    let mut lengths = vec![];
    for (shape, _) in run {
        lengths.push(chain_samples(shape, 2)?.1);
    }
    let total: f64 = lengths.iter().sum();
    let mut out: Vec<DVec3> = vec![];
    for ((shape, against), length) in run.iter().zip(&lengths) {
        let share = length / total.max(1e-12);
        let count = ((f64::from(n) * share).ceil() as u32).max(2);
        let (mut points, _) = chain_samples(shape, count)?;
        if *against {
            points.reverse();
        }
        let skip = usize::from(!out.is_empty());
        out.extend(points.into_iter().skip(skip));
    }
    Ok((out, total))
}

/// What [`build`] gives: the surface, what each curve given came to, how near it
/// came to each guide.
pub(crate) type Skinned = (NamedShape, Vec<Met>, Vec<Option<f64>>);

/// A surface tool's result: the bodies after it, its surface, what its picks
/// found, what each of its curves came to.
pub(crate) type SurfaceBuilt = (crate::bodies::Bodies, NamedShape, crate::Resolved, Vec<Met>);

/// What [`build`] is asked for.
pub(crate) struct Skinning<'a> {
    pub feature: u64,
    pub role: &'a str,
    /// Every curve given; a chain's rows are places in it.
    pub given: &'a [Given],
    pub facts: &'a [EdgeFacts],
    /// How each is met (`Contact` where it has no face).
    pub contact: &'a [Contact],
    /// What each row says of the row before it.
    pub joined: &'a [Option<bool>],
    pub sections: &'a [Chain],
    pub guides: Vec<velarium::Guide>,
    /// Each guide's own curves, an edge each: joined into one, what bounds
    /// the surface along a side the guide runs along ([`side_curves`]).
    pub guide_curves: Vec<Vec<Shape>>,
    pub opts: SkinOpts,
}

/// A guide's own curves, to bound the surface by where the guide runs along
/// its side: each edge of it. None where one cannot be read: the side is
/// then the surface's own curve along the guide.
pub(crate) fn side_curves(guide: &Shape) -> Vec<Shape> {
    (1..=guide.count(Kind::Edge))
        .map(|i| sub_shapes(guide, Kind::Edge, &[i]).map(|one| one.shape))
        .collect::<Result<_, _>>()
        .unwrap_or_default()
}

/// Whether a failure is about its guides. By the message's id, never by its
/// words: a new wording must not change what is built.
pub(crate) fn blames_guides(message: &cad_words::Text) -> bool {
    [
        words::A_GUIDE_CANNOT_BE_READ,
        cad_words::features::loft::THESE_PROFILES_DO_NOT_LOFT_ALONG,
        cad_words::features::velar::THE_FILL_RUNS_FAR_PAST_ITS,
        cad_words::occt::sweeps::A_LOFT_WITH_GUIDE_CURVES_TAKES,
    ]
    .into_iter()
    .any(|m| message.is(m))
}

/// Velarium's skin through its sections, its faces bounded by copies of the
/// edges it was given, named from them. The surface, what each curve given came
/// to, and how near it came to each guide.
pub(crate) fn build(s: &Skinning<'_>, cancel: &Cancel) -> Result<Skinned, BuildError> {
    let tips = tips_of(s.given)?;
    // a curve goes as its first row asks: only that row has a choice in the
    // panel, as the sides of a fill go as the first edge of each
    let asked = |i: usize| {
        let head = s
            .sections
            .iter()
            .find(|c| c.rows.iter().any(|(r, _)| *r == i))
            .and_then(|c| c.rows.iter().map(|(r, _)| *r).min());
        s.contact[head.unwrap_or(i)]
    };
    let order_of = |i: usize| {
        if s.given[i].face.is_some() {
            asked(i).order()
        } else {
            0
        }
    };
    // only the ends are met: between them a surface only passes through
    let last = s.sections.len() - 1;
    let end_row = |i: usize| {
        s.sections[0].rows.iter().any(|(r, _)| *r == i)
            || s.sections[last].rows.iter().any(|(r, _)| *r == i)
    };
    let order_at = |i: usize| if end_row(i) { order_of(i) } else { 0 };
    let mut sections = vec![];
    for chain in s.sections {
        let parts = sides_of(s.given, s.facts, &chain.rows, &order_at)?;
        let joints = joints_of(chain, &tips, s.joined)
            .into_iter()
            .map(|(a, b, corner)| said_of(s.joined, a, b).map(|_| corner))
            .collect();
        sections.push(velarium::Section { parts, joints });
    }
    let options = velarium::SkinOptions {
        start_tension: s.opts.start_tension,
        end_tension: s.opts.end_tension,
        ..velarium::SkinOptions::default()
    };
    let guides = s.guides.clone();
    if let Some(path) = std::env::var_os("CAD_SKIN_REQUEST") {
        // what Velarium's skin is given, to try it apart from the engine
        let request = serde_json::json!({
            "sections": sections,
            "guides": guides,
            "start_tension": options.start_tension,
            "end_tension": options.end_tension,
        });
        let _ = std::fs::write(crate::request_file(path, "skin"), request.to_string());
    }
    let made = crate::apart(cancel, "Velarium's skin", move || {
        crate::solved::skin(&sections, &guides, &options)
    });
    let skinned = match made.as_deref() {
        Some(Ok(x)) => x,
        Some(Err(e)) => {
            return Err(
                BuildError::new(words::DOES_NOT_BUILD, crate::velar::velarium_words(e))
                    .detail(e.to_string()),
            );
        }
        None if cancel.is_cancelled() => return Err(BuildError::cancelled()),
        None => {
            return Err(BuildError::new(
                words::DOES_NOT_BUILD,
                words::THE_SURFACE_DOES_NOT_BUILD,
            ));
        }
    };
    // the edges that bound it: the first section's, then the last's
    let mut flat: Vec<usize> = vec![];
    for &(i, _) in &s.sections[0].rows {
        flat.push(i);
    }
    let first_parts = flat.len() as u32;
    if last > 0 {
        for &(i, _) in &s.sections[last].rows {
            flat.push(i);
        }
    }
    let mut faces: Vec<Shape> = vec![];
    let mut face_of: Vec<Option<u32>> = vec![];
    for &i in &flat {
        face_of.push(s.given[i].face.clone().map(|x| {
            faces.push(x);
            (faces.len() - 1) as u32
        }));
    }
    let degree = skinned
        .patches
        .first()
        .map_or(3, |p| p.surface.degree as u32);
    let mut patches = vec![];
    let mut runs = vec![];
    for (k, p) in skinned.patches.iter().enumerate() {
        let f = &p.surface;
        patches.push(fills::SkinPatch {
            nu: f.nu as u32,
            nv: f.nv as u32,
            poles: f.poles.iter().flat_map(|q| [q.x, q.y, q.z]).collect(),
            knots_u: f.knots_u.clone(),
            knots_v: f.knots_v.clone(),
            closed: p.closed,
        });
        for (rows, is_last) in [(&p.first, false), (&p.last, true)] {
            for r in rows {
                let edge = r.part as u32 + if r.section == 0 { 0 } else { first_parts };
                runs.push(fills::SkinRun {
                    patch: k as u32,
                    last: is_last,
                    edge,
                    t: r.t.clone(),
                    u: r.u.clone(),
                });
            }
        }
    }
    let mut shapes: Vec<&Shape> = flat.iter().map(|&i| &s.given[i].edge.shape).collect();
    // a guide along a side of the surface bounds it there with its own curve,
    // as the ends are bounded by theirs: a surface made the other side of the
    // guide then has the same edge, and the two knit
    let mut sides = vec![];
    for (g, side) in skinned.report.sides.iter().enumerate() {
        if let (Some(last), Some(curves)) = (side, s.guide_curves.get(g)) {
            for curve in curves {
                sides.push(fills::SkinSide {
                    last: *last,
                    edge: shapes.len() as u32,
                });
                shapes.push(curve);
            }
        }
    }
    let face_refs: Vec<&Shape> = faces.iter().collect();
    let made = fills::skin_faces(
        degree,
        skinned.closed,
        &patches,
        &runs,
        &sides,
        &shapes,
        &face_refs,
        &face_of,
    )
    .map_err(|e| failure(e, words::THE_SURFACE_MAKES_NO_FACE_BETWEEN))?;
    let inputs: Vec<&NamedShape> = flat.iter().map(|&i| &s.given[i].edge).collect();
    let tool = name(s.feature, s.role, &inputs, made).map_err(naming_failure)?;
    // what each pick came to
    let mut met = vec![Met::default(); s.given.len()];
    for (i, m) in met.iter_mut().enumerate() {
        m.asked = asked(i);
        m.no_face = m.asked != Contact::Contact && s.given[i].face.is_none();
        m.between = !end_row(i);
    }
    for (e, q) in [(0, 0), (1, last)] {
        let rows = &s.sections[q].rows;
        let pull = skinned.report.pulls[e];
        if let Some(&(i, _)) = rows.get(pull.map_or(0, |p| p.part)) {
            met[i].end = Some(End {
                last: e == 1,
                pull: pull.map(|p| Pull {
                    at: p.at.to_array(),
                    way: p.way.to_array(),
                    reach: p.reach,
                }),
                no_face: rows.iter().all(|&(i, _)| s.given[i].face.is_none()),
            });
        }
    }
    for (q, chain) in s.sections.iter().enumerate() {
        let reports = &skinned.report.sections[q];
        for (part, &(i, _)) in chain.rows.iter().enumerate() {
            met[i].section = Some(q as u32);
            if let Some(r) = reports.get(part) {
                met[i].gap = r.gap;
                met[i].angle = r.angle;
                met[i].curvature = r.curvature;
            }
        }
        for (a, b, corner) in joints_of(chain, &tips, s.joined) {
            if corner {
                continue;
            }
            if a + 1 == b {
                met[b].joined = true;
            } else if b + 1 == a {
                met[a].joined = true;
            }
        }
    }
    Ok((tool, met, skinned.report.guides.clone()))
}

/// A surface Loft's sections on Velarium: `profiles` as its chains, in order,
/// each curve's own row said of in the [`Met`]s that come back, and its guides
/// followed, each the rows of one run ([`guide_runs`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn loft(
    feature: u64,
    profiles: &[Profile],
    guide_runs: &[Vec<(Shape, bool)>],
    opts: SkinOpts,
    cx: &Cx<'_>,
    sections: &[(Plane, NamedShape)],
    cancel: &Cancel,
) -> Result<Skinned, BuildError> {
    let mut given: Vec<Given> = vec![];
    let mut contact: Vec<Contact> = vec![];
    let mut joined: Vec<Option<bool>> = vec![];
    let mut others: Vec<bool> = vec![];
    // the given's rows of each stretch of the profiles: a run of curves, or a
    // whole sketch, region or face
    let mut groups: Vec<std::ops::Range<usize>> = vec![];
    // which row of `profiles` each given is, for what it came to
    let mut row_of: Vec<usize> = vec![];
    let mut k = 0;
    let mut refused: Vec<(&'static str, usize, Refusal)> = vec![];
    let mut sketch_at = 0;
    while k < profiles.len() {
        let from = given.len();
        match &profiles[k] {
            Profile::Curve(_) => {
                let at = k;
                let mut run = vec![];
                while let Some(Profile::Curve(m)) = profiles.get(k) {
                    run.push(m.clone());
                    k += 1;
                }
                let run = with_rims(cx, &run);
                for (m, &from) in run.rows.iter().zip(&run.pick) {
                    match given_edge(feature, "loft.curve", cx, &m.curve) {
                        Ok(g) => {
                            given.push(g);
                            contact.push(m.contact);
                            joined.push(m.joined);
                            others.push(m.other_face);
                            row_of.push(at + from);
                        }
                        Err(r) => {
                            refused.push(("profiles", Profile::place(profiles, at + from), r))
                        }
                    }
                }
            }
            _ => {
                let (_, shape) = &sections[sketch_at];
                sketch_at += 1;
                for i in 1..=(shape.topology.edges.len() as u32) {
                    let made = sub_shapes(&shape.shape, Kind::Edge, &[i])
                        .map_err(|e| failure(e, words::THESE_CURVES_MAKE_NO_SURFACE))?;
                    let edge =
                        name(feature, "loft.section", &[shape], made).map_err(naming_failure)?;
                    let closed =
                        edge.topology.edges.first().is_some_and(|e| {
                            e.first_vertex != 0 && e.first_vertex == e.last_vertex
                        });
                    given.push(Given {
                        edge,
                        closed,
                        face: None,
                        two: None,
                    });
                    contact.push(Contact::Contact);
                    joined.push(None);
                    others.push(false);
                    row_of.push(k);
                }
                k += 1;
            }
        }
        groups.push(from..given.len());
    }
    if !refused.is_empty() {
        return Err(refusals(&refused));
    }
    let facts = facts_of(&given)?;
    let asks: Vec<(Contact, bool)> = contact
        .iter()
        .copied()
        .zip(others.iter().copied())
        .collect();
    choose_faces(&mut given, &facts, &asks)?;
    // each stretch's chains: a row says it is apart from the one before it
    let mut chains: Vec<Chain> = vec![];
    for g in &groups {
        let part: Vec<EdgeFacts> = facts[g.clone()].to_vec();
        for c in curves_of(&part, &joined[g.clone()], &[]) {
            chains.push(Chain {
                rows: c.rows.iter().map(|(i, a)| (*i + g.start, *a)).collect(),
                closed: c.closed,
            });
        }
    }
    if chains.len() < 2 {
        return Err(BuildError::new(
            words::TOO_FEW_PROFILES,
            words::A_LOFT_NEEDS_TWO_OR_MORE,
        ));
    }
    let mut guides = vec![];
    let mut guide_curves = vec![];
    for run in guide_runs {
        guides.push(velarium::Guide {
            points: run_points(run)?,
        });
        guide_curves.push(
            run.iter()
                .flat_map(|(shape, _)| side_curves(shape))
                .collect(),
        );
    }
    let (tool, met, gaps) = build(
        &Skinning {
            feature,
            role: "loft",
            given: &given,
            facts: &facts,
            contact: &contact,
            joined: &joined,
            sections: &chains,
            guides,
            guide_curves,
            opts,
        },
        cancel,
    )?;
    // what each curve row came to; a sketch's whole is its first edge's say
    let mut by_row = vec![Met::default(); profiles.len()];
    let mut told = vec![false; profiles.len()];
    for (i, m) in met.into_iter().enumerate() {
        let r = row_of[i];
        let is_curve = matches!(profiles[r], Profile::Curve(_));
        if is_curve && told[r] {
            // a rim a seam splits: one row
            by_row[r].with_piece(&m);
        } else if is_curve || by_row[r] == Met::default() {
            by_row[r] = m;
            told[r] = true;
        }
    }
    Ok((tool, by_row, gaps))
}

/// Pairs of a direction's rows that touch at a corner: a curve of a network
/// runs on through a smooth joint only. Places in `given`, for [`chains_of`].
fn cornered(
    rows: std::ops::Range<usize>,
    facts: &[EdgeFacts],
    tips: &[Tips],
) -> Vec<(usize, usize)> {
    let reach = reach_of(facts);
    let mut out = vec![];
    for i in rows.clone() {
        for j in rows.clone() {
            if j <= i {
                continue;
            }
            for (ia, at_a) in [(false, facts[i].end), (true, facts[i].start)] {
                for (ib, at_b) in [(false, facts[j].start), (true, facts[j].end)] {
                    if dist(at_a, at_b) > reach {
                        continue;
                    }
                    let leave = if ia {
                        tips[i].start_way * -1.0
                    } else {
                        tips[i].end_way
                    };
                    let enter = if ib {
                        tips[j].end_way * -1.0
                    } else {
                        tips[j].start_way
                    };
                    if leave.angle_between(enter).to_degrees() > CORNER {
                        out.push((i, j));
                    }
                }
            }
        }
    }
    out
}

/// A chain's points, along it, with which row and curve parameter each is.
fn chain_points(
    chain: &Chain,
    given: &[Given],
    facts: &[EdgeFacts],
) -> Result<Vec<(DVec3, usize, f64)>, BuildError> {
    let mut out = vec![];
    for &(i, against) in &chain.rows {
        let n = 129u32.max((facts[i].length * 2.0).min(1024.0) as u32);
        let ask = SideAsk {
            face: None,
            order: 0,
            against,
            count: n,
        };
        let s = fills::velar_sides(&[&given[i].edge.shape], &[], &[ask])
            .map_err(|e| failure(e, words::ITS_CURVES_CANNOT_BE_READ))?;
        for (p, t) in s[0].points.iter().zip(&s[0].params) {
            out.push((v3(*p), i, *t));
        }
    }
    Ok(out)
}

/// Where two chains come nearest: the index along each, and how far apart.
fn nearest_pair(a: &[(DVec3, usize, f64)], b: &[(DVec3, usize, f64)]) -> (usize, usize, f64) {
    let mut best = (0, 0, f64::INFINITY);
    for (i, p) in a.iter().enumerate() {
        for (j, q) in b.iter().enumerate() {
            let d = p.0.distance_squared(q.0);
            if d < best.2 {
                best = (i, j, d);
            }
        }
    }
    (best.0, best.1, best.2.sqrt())
}

/// A Boundary on Velarium, one way its curves are met as
/// asked however many there are. Through one direction: a loft through its
/// chains, or a fill round the one loop they make. Closed curves one way and
/// open ones across: the open ones its guides. Open both ways: the first and
/// last of each bound it, wherever along each other they cross (past a crossing
/// a curve is cut back), the rest passed through.
pub(crate) fn boundary(
    feature: u64,
    b: &crate::surface::Boundary,
    opts: SkinOpts,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<SurfaceBuilt, BuildError> {
    if b.first.len() + b.second.len() < 2 {
        return Err(BuildError::new(
            words::TOO_FEW_CURVES,
            words::A_BOUNDARY_SURFACE_TAKES_TWO_OR,
        ));
    }
    let first = with_rims(cx, &b.first);
    let second = with_rims(cx, &b.second);
    let picks: Vec<usize> = first
        .pick
        .iter()
        .copied()
        .chain(second.pick.iter().map(|k| k + b.first.len()))
        .collect();
    let (bodies, tool, verdicts, met) =
        boundary_of(feature, &first, &second, opts, b.settled, cx, cancel)?;
    Ok((bodies, tool, verdicts, per_pick(met, &picks)))
}

/// [`boundary`], its directions as the rows a build reads.
fn boundary_of(
    feature: u64,
    first_rows: &Rows,
    second_rows: &Rows,
    opts: SkinOpts,
    settled: bool,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<SurfaceBuilt, BuildError> {
    use crate::bodies::{Merge, add_tool};
    let n1 = first_rows.rows.len();
    let total = n1 + second_rows.rows.len();
    let rows: Vec<&Meeting> = first_rows.rows.iter().chain(&second_rows.rows).collect();
    let mut given = read_rows(feature, "boundary.curve", "first", cx, first_rows)?;
    given.extend(read_rows(
        feature,
        "boundary.curve",
        "second",
        cx,
        second_rows,
    )?);
    let verdicts = cx.take_verdicts();
    let mut facts = facts_of(&given)?;
    let contact: Vec<Contact> = rows.iter().map(|m| m.contact).collect();
    let joined: Vec<Option<bool>> = rows.iter().map(|m| m.joined).collect();
    let asks: Vec<(Contact, bool)> = rows.iter().map(|m| (m.contact, m.other_face)).collect();
    choose_faces(&mut given, &facts, &asks)?;
    let tips = tips_of(&given)?;
    let one_way = n1 == 0 || n1 == total;
    if one_way {
        let chains = curves_of(&facts, &joined, &[]);
        match chains.as_slice() {
            [] => {
                return Err(BuildError::new(
                    words::DOES_NOT_BUILD,
                    words::THESE_CURVES_MAKE_NO_SURFACE,
                ));
            }
            // the one loop: what fills it
            [only] if only.closed => {
                let (tool, _, met) = crate::velar::fill_round(
                    feature,
                    "boundary.fill",
                    false,
                    None,
                    &given,
                    &facts,
                    &contact,
                    &joined,
                    &[],
                    0,
                    settled,
                    cancel,
                )?;
                let bodies = add_tool(feature, &tool, cx.bodies, Merge::Off, cancel)?;
                return Ok((bodies, tool, verdicts, met));
            }
            [_] => {
                return Err(BuildError::new(
                    words::TOO_FEW_CURVES,
                    words::THESE_CURVES_RUN_ON_FROM_ONE,
                ));
            }
            _ => {}
        }
        let (tool, met, _) = build(
            &Skinning {
                feature,
                role: "boundary",
                given: &given,
                facts: &facts,
                contact: &contact,
                joined: &joined,
                sections: &chains,
                guides: vec![],
                guide_curves: vec![],
                opts,
            },
            cancel,
        )?;
        let bodies = add_tool(feature, &tool, cx.bodies, Merge::Off, cancel)?;
        return Ok((bodies, tool, verdicts, met));
    }
    // both directions: each row runs on only where it runs smoothly, or where
    // it was said to
    let way = |range: std::ops::Range<usize>| -> Vec<Chain> {
        let part: Vec<EdgeFacts> = facts[range.clone()].to_vec();
        let corners: Vec<(usize, usize)> = cornered(range.clone(), &facts, &tips)
            .iter()
            .map(|(a, b)| (*a - range.start, *b - range.start))
            .collect();
        curves_of(&part, &joined[range.clone()], &corners)
            .into_iter()
            .map(|c| Chain {
                rows: c.rows.iter().map(|(i, a)| (*i + range.start, *a)).collect(),
                closed: c.closed,
            })
            .collect()
    };
    let first = way(0..n1);
    let second = way(n1..total);
    // curves of one direction left apart at a corner, nothing said of them: what
    // may be why the rest does not meet, the panel lighting the link between them
    let left_apart = |range: std::ops::Range<usize>| {
        cornered(range, &facts, &tips)
            .iter()
            .any(|(a, b)| said_of(&joined, *a, *b).is_none())
    };
    let corner_hint: cad_words::Text = if left_apart(0..n1) || left_apart(n1..total) {
        words::CURVES_THAT_TOUCH_AT_A_CORNER.into()
    } else {
        cad_words::Text::default()
    };
    let closed_way = |c: &[Chain]| c.len() >= 2 && c.iter().all(|x| x.closed);
    let open_way = |c: &[Chain]| c.iter().all(|x| !x.closed);
    if (closed_way(&first) && open_way(&second)) || (closed_way(&second) && open_way(&first)) {
        // hoops and ribs: the ribs its guides
        let (hoops, ribs) = if closed_way(&first) {
            (&first, &second)
        } else {
            (&second, &first)
        };
        let mut guides = vec![];
        let mut guide_curves = vec![];
        for r in ribs {
            let points: Vec<DVec3> = chain_points(r, &given, &facts)?
                .into_iter()
                .map(|p| p.0)
                .collect();
            guides.push(velarium::Guide { points });
            guide_curves.push(
                r.rows
                    .iter()
                    .flat_map(|(i, _)| side_curves(&given[*i].edge.shape))
                    .collect(),
            );
        }
        let (tool, mut met, _) = build(
            &Skinning {
                feature,
                role: "boundary",
                given: &given,
                facts: &facts,
                contact: &contact,
                joined: &joined,
                sections: hoops,
                guides,
                guide_curves,
                opts,
            },
            cancel,
        )
        .map_err(|e| {
            if blames_guides(&e.message) {
                BuildError::new(
                    words::DOES_NOT_BUILD,
                    words::EACH_OPEN_CURVE_MUST_CROSS_EVERY,
                )
                .detail(e.message.english())
            } else {
                e
            }
        })?;
        number_curves(&mut met, &first, &second);
        let bodies = add_tool(feature, &tool, cx.bodies, Merge::Off, cancel)?;
        return Ok((bodies, tool, verdicts, met));
    }
    if first.iter().chain(&second).any(|c| c.closed) {
        return Err(BuildError::new(
            words::CLOSED_CURVES,
            words::A_CLOSED_CURVE_GOES_WITH_CLOSED,
        ));
    }
    // the outer curves bound it; those between it passes through
    let mut outer: Vec<Chain> = vec![first[0].clone()];
    if first.len() > 1 {
        outer.push(first[first.len() - 1].clone());
    }
    outer.push(second[0].clone());
    if second.len() > 1 {
        outer.push(second[second.len() - 1].clone());
    }
    let inner: Vec<Chain> = first[1..first.len().saturating_sub(1).max(1)]
        .iter()
        .chain(second[1..second.len().saturating_sub(1).max(1)].iter())
        .cloned()
        .collect();
    // four sides that cross rather than meet are cut back to where they cross
    if first.len() >= 2 && second.len() >= 2 {
        let points: Vec<Vec<(DVec3, usize, f64)>> = outer
            .iter()
            .map(|c| chain_points(c, &given, &facts))
            .collect::<Result<_, _>>()?;
        let reach = 1e-2 * facts.iter().map(|f| f.length).fold(1.0f64, f64::max);
        // (a, c), (a, d), (b, c), (b, d): outer[0], [1] one way, [2], [3] the other
        // each crossing: where along the samples, the row, its exact parameter
        let mut cut: Vec<Vec<(usize, usize, f64)>> = vec![vec![]; 4];
        for (x, y) in [(0, 2), (0, 3), (1, 2), (1, 3)] {
            let (i, j, _) = nearest_pair(&points[x], &points[y]);
            let (rx, ry) = (points[x][i].1, points[y][j].1);
            let (tx, ty, d) = fills::edges_nearest(&given[rx].edge.shape, &given[ry].edge.shape)
                .map_err(|e| failure(e, words::THESE_CURVES_MAKE_NO_SURFACE))?;
            if d > reach {
                let word = |k: usize| {
                    if k < 2 {
                        (words::DIRECTION_1, if k == 0 { "first" } else { "last" })
                    } else {
                        (words::DIRECTION_2, if k == 2 { "first" } else { "last" })
                    }
                };
                return Err(BuildError::new(
                    words::DO_NOT_MEET,
                    words::word_s_word2_curve_and_y(
                        corner_hint.clone(),
                        format!("{:.3}", d),
                        word(x).0,
                        word(x).1,
                        word(y).0,
                        word(y).1,
                    ),
                ));
            }
            cut[x].push((i, rx, tx));
            cut[y].push((j, ry, ty));
        }
        for (k, chain) in outer.iter_mut().enumerate() {
            let p = &points[k];
            cut[k].sort_by_key(|c| c.0);
            let (lo, hi) = (cut[k][0], cut[k][cut[k].len() - 1]);
            let near_end = |at: usize, end: usize| p[at].0.distance(p[end].0) <= reach_of(&facts);
            if near_end(lo.0, 0) && near_end(hi.0, p.len() - 1) {
                continue;
            }
            // cut each curve it runs over back to the two crossings
            let mut rows = vec![];
            for &(i, against) in &chain.rows {
                let of_it: Vec<usize> = (lo.0..=hi.0).filter(|at| p[*at].1 == i).collect();
                let (Some(&a), Some(&z)) = (of_it.first(), of_it.last()) else {
                    continue;
                };
                let ta = if lo.1 == i { lo.2 } else { p[a].2 };
                let tz = if hi.1 == i { hi.2 } else { p[z].2 };
                let (t0, t1) = (ta.min(tz), ta.max(tz));
                let made = fills::edge_part(&given[i].edge.shape, t0, t1)
                    .map_err(|e| failure(e, words::THESE_CURVES_MAKE_NO_SURFACE))?;
                let edge = name(feature, "boundary.part", &[&given[i].edge], made)
                    .map_err(naming_failure)?;
                let at = given.len();
                let (face, two) = (given[i].face.clone(), None);
                given.push(Given {
                    edge,
                    closed: false,
                    face,
                    two,
                });
                rows.push((at, against, i));
            }
            *chain = Chain {
                rows: rows.iter().map(|r| (r.0, r.1)).collect(),
                closed: false,
            };
        }
        facts = facts_of(&given)?;
    }
    let extra = given.len() - total;
    let mut contact_all = contact.clone();
    let mut joined_all = joined.clone();
    // a part cut from a row asks what the row asks
    for k in 0..extra {
        let at = total + k;
        let from = (0..total)
            .find(|i| {
                outer.iter().flat_map(|c| &c.rows).any(|(r, _)| *r == at)
                    && facts[*i].length + 1e-6 >= facts[at].length
                    && same_curve(&facts[*i], &facts[at])
            })
            .unwrap_or(0);
        contact_all.push(contact[from]);
        joined_all.push(None);
    }
    let in_outer: Vec<usize> = outer
        .iter()
        .flat_map(|c| c.rows.iter().map(|r| r.0))
        .collect();
    let bound: Vec<Given> = in_outer.iter().map(|&i| clone_given(&given[i])).collect();
    let bound_facts: Vec<EdgeFacts> = in_outer.iter().map(|&i| facts[i].clone()).collect();
    let bound_contact: Vec<Contact> = in_outer.iter().map(|&i| contact_all[i]).collect();
    let bound_joined: Vec<Option<bool>> = in_outer.iter().map(|&i| joined_all[i]).collect();
    // the curves between it passes through
    let mut guides = vec![];
    for c in &inner {
        for &(i, _) in &c.rows {
            guides.push(crate::surface::Guide {
                edge: Some(given[i].edge.clone()),
                point: None,
                run: vec![],
            });
        }
    }
    let guide_count = guides.len();
    let chained = chains_of(&bound_facts, &[]);
    if chained.len() != 1 || !chained[0].closed {
        return Err(BuildError::new(
            words::DO_NOT_MEET,
            words::the_first_and_last_curves_of(corner_hint.clone()),
        ));
    }
    let (tool, _, bound_met) = crate::velar::fill_round(
        feature,
        "boundary.network",
        false,
        None,
        &bound,
        &bound_facts,
        &bound_contact,
        &bound_joined,
        &guides,
        guide_count,
        settled,
        cancel,
    )?;
    let mut met = vec![Met::default(); total];
    for (k, &i) in in_outer.iter().enumerate() {
        let row = if i < total {
            i
        } else {
            (0..total)
                .find(|r| same_curve(&facts[*r], &facts[i]))
                .unwrap_or(0)
        };
        met[row] = bound_met[k].clone();
        // that says of places in `bound`, whichever way each curve was walked
        met[row].joined = false;
    }
    for c in &inner {
        for &(i, _) in &c.rows {
            met[i].between = true;
        }
    }
    for c in first.iter().chain(&second) {
        for (a, b, corner) in joints_of(c, &tips, &joined) {
            if corner {
                continue;
            }
            if a + 1 == b {
                met[b].joined = true;
            } else if b + 1 == a {
                met[a].joined = true;
            }
        }
    }
    number_curves(&mut met, &first, &second);
    let bodies = add_tool(feature, &tool, cx.bodies, Merge::Off, cancel)?;
    Ok((bodies, tool, verdicts, met))
}

/// Each row of a network or of hoops and ribs says which curve it is part of,
/// whatever it came to in the surface (a rib is a guide, a curve between the
/// outer ones only passed through).
fn number_curves(met: &mut [Met], first: &[Chain], second: &[Chain]) {
    for (q, chain) in first.iter().chain(second).enumerate() {
        for &(i, _) in &chain.rows {
            if let Some(m) = met.get_mut(i) {
                m.section = Some(q as u32);
            }
        }
    }
}

fn clone_given(g: &Given) -> Given {
    Given {
        edge: g.edge.clone(),
        closed: g.closed,
        face: g.face.clone(),
        two: g.two.clone(),
    }
}

/// Whether one edge lies along another: its middle on it, near enough for a
/// part cut from the whole.
fn same_curve(whole: &EdgeFacts, part: &EdgeFacts) -> bool {
    let mid = part.along[4];
    whole
        .along
        .windows(2)
        .any(|w| dist(mid, w[0]) + dist(mid, w[1]) <= dist(w[0], w[1]) * 1.02 + 1e-6)
}

/// A box's rows as read: each row's edge, a refusal lit on the pick it came from.
pub(crate) fn read_rows(
    feature: u64,
    role: &str,
    input: &'static str,
    cx: &Cx<'_>,
    rows: &Rows,
) -> Result<Vec<Given>, BuildError> {
    let mut out = vec![];
    let mut refused = vec![];
    for (m, &k) in rows.rows.iter().zip(&rows.pick) {
        match given_edge(feature, role, cx, &m.curve) {
            Ok(g) => out.push(g),
            Err(r) => refused.push((input, k, r)),
        }
    }
    if refused.is_empty() {
        Ok(out)
    } else {
        Err(refusals(&refused))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rim a seam splits is one row of the panel, saying the worst of its
    /// pieces and where its first sits, and the rows below it keep their own.
    #[test]
    fn a_rim_a_seam_splits_says_one_thing_and_those_after_it_their_own() {
        let row = |section: u32, joined: bool, gap: f64, angle: Option<f64>| Met {
            section: Some(section),
            joined,
            gap,
            angle,
            ..Met::default()
        };
        let met = vec![
            row(0, false, 0.1, Some(1.0)),
            row(0, true, 0.3, Some(0.5)),
            row(1, false, 0.2, None),
            row(2, false, 0.0, None),
            row(2, true, 0.4, Some(2.0)),
        ];
        let picks = per_pick(met, &[0, 0, 1, 2, 2]);
        assert_eq!(
            picks,
            [
                row(0, false, 0.3, Some(1.0)),
                row(1, false, 0.2, None),
                row(2, false, 0.4, Some(2.0)),
            ]
        );
    }

    /// A row said to start a curve divides those above it from those below;
    /// rows said to run on, one after another, are one curve whichever two of
    /// them meet; else nothing was said.
    #[test]
    fn what_was_said_of_two_rows_reads_down_the_box() {
        let j = [None, Some(true), Some(true), Some(false), None];
        assert_eq!(said_of(&j, 0, 1), Some(true));
        assert_eq!(said_of(&j, 2, 0), Some(true), "not next to each other");
        assert_eq!(said_of(&j, 2, 3), Some(false));
        assert_eq!(said_of(&j, 0, 4), Some(false), "across the divide");
        assert_eq!(said_of(&j, 3, 4), None);
        assert_eq!(said_of(&j, 1, 1), None);
        assert_eq!(rows_apart(&j, 0..5).len(), 3 * 2);
        assert!(rows_apart(&j, 0..5).contains(&(4, 0)));
        assert!(rows_apart(&j, 0..3).is_empty(), "the divide is past them");
    }

    fn edge(start: [f64; 3], end: [f64; 3]) -> EdgeFacts {
        EdgeFacts {
            start,
            end,
            length: dist(start, end),
            along: [[0.0; 3]; 9],
        }
    }

    fn rows(chains: &[Chain]) -> Vec<Vec<usize>> {
        chains
            .iter()
            .map(|c| {
                let mut r: Vec<usize> = c.rows.iter().map(|x| x.0).collect();
                r.sort_unstable();
                r
            })
            .collect()
    }

    /// Two that touch are one curve. Where three meet nothing is guessed; said
    /// of two, those two are one, and the third stays a curve of its own.
    #[test]
    fn three_edges_at_a_point_are_not_joined_unless_said() {
        let o = [0.0, 0.0, 0.0];
        let (a, b, c) = ([10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]);
        let two = [edge(a, o), edge(o, b)];
        assert_eq!(rows(&curves_of(&two, &[None, None], &[])), [vec![0, 1]]);

        let three = [edge(a, o), edge(o, b), edge(o, c)];
        let none = [None, None, None];
        assert_eq!(
            rows(&curves_of(&three, &none, &[])),
            [vec![0], vec![1], vec![2]]
        );
        let said = [None, Some(true), None];
        assert_eq!(rows(&curves_of(&three, &said, &[])), [vec![0, 1], vec![2]]);
        // a split settles it too: what is left at the point is two
        let split = [None, Some(false), None];
        assert_eq!(rows(&curves_of(&three, &split, &[])), [vec![0], vec![1, 2]]);
        // what nobody picked keeps running on
        assert_eq!(rows(&chains_of(&three, &[])).len(), 2);
    }

    /// A row in another curve already still counts at the point; a run coming
    /// back round to its own start does not fork.
    #[test]
    fn a_loop_is_no_fork() {
        let (p, q, r) = ([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]);
        let loop_of_three = [edge(p, q), edge(q, r), edge(r, p)];
        let found = curves_of(&loop_of_three, &[None, None, None], &[]);
        assert_eq!(found.len(), 1);
        assert!(found[0].closed);
    }
}
