//! Resolving references, one or many: cad-topo's one-pass matcher.
//!
//! An id is looked up in the shape's table; what an earlier operation split
//! or merged is followed through the derivation table's index of children
//! (built once a shape); what is left is matched by geometry against an
//! index of the shape's elements on a grid of their boxes (built once a
//! shape, kept with it), each candidate checked by its carrier; an edge
//! nothing matches is followed into the edges end to end where it ran
//! (`end_to_end`). A mass
//! re-match is one pass over the references, never a search of the whole
//! shape per reference (FreeCAD's re-finding by geometry took 639 s for
//! 7,286 elements, the element-ids spike: a search per element).

use crate::id::ElementId;
use crate::named::{NamedShape, Role};
use crate::reference::{
    Reference, Signature, Verdict, boxes_meet, carrier_gap, dist, score, shifted_onto, signature,
    tolerance,
};
use cad_occt::Kind;
use std::collections::{BTreeSet, HashMap};

/// One kind's elements on a grid of their boxes.
#[derive(Default)]
struct Grid {
    cell: f64,
    origin: [f64; 3],
    cells: HashMap<[i64; 3], Vec<u32>>,
    /// Elements whose box covers too many cells to file: always looked at.
    big: Vec<u32>,
    count: u32,
}

/// The shape's elements on a grid, kind by kind.
pub(crate) struct GeoIndex {
    grids: [Grid; 3],
}

const MAX_CELLS: i64 = 64;

impl Grid {
    fn build(shape: &NamedShape, kind: Kind) -> Grid {
        let n = shape.elements(kind).len() as u32;
        let boxes: Vec<([f64; 3], [f64; 3])> = (1..=n)
            .filter_map(|i| signature(shape, kind, i).map(|s| (s.low, s.high)))
            .collect();
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for (l, h) in &boxes {
            for k in 0..3 {
                low[k] = low[k].min(l[k]);
                high[k] = high[k].max(h[k]);
            }
        }
        if boxes.is_empty() {
            return Grid::default();
        }
        let diag =
            ((high[0] - low[0]).powi(2) + (high[1] - low[1]).powi(2) + (high[2] - low[2]).powi(2))
                .sqrt();
        let cell = (diag / (boxes.len() as f64).cbrt().max(1.0)).max(1e-3);
        let mut g = Grid {
            cell,
            origin: low,
            cells: HashMap::new(),
            big: vec![],
            count: n,
        };
        for (i, (l, h)) in boxes.iter().enumerate() {
            let a = g.at(*l);
            let b = g.at(*h);
            let span = (b[0] - a[0] + 1) * (b[1] - a[1] + 1) * (b[2] - a[2] + 1);
            if span > MAX_CELLS {
                g.big.push(i as u32 + 1);
                continue;
            }
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        g.cells.entry([x, y, z]).or_default().push(i as u32 + 1);
                    }
                }
            }
        }
        g
    }

    fn at(&self, p: [f64; 3]) -> [i64; 3] {
        let c = |k: usize| ((p[k] - self.origin[k]) / self.cell).floor() as i64;
        [c(0), c(1), c(2)]
    }

    /// The elements whose boxes may meet `[low, high]`.
    fn near(&self, low: [f64; 3], high: [f64; 3], tol: f64) -> Vec<u32> {
        if self.count == 0 {
            return vec![];
        }
        let a = self.at([low[0] - tol, low[1] - tol, low[2] - tol]);
        let b = self.at([high[0] + tol, high[1] + tol, high[2] + tol]);
        let span = (b[0] - a[0] + 1) * (b[1] - a[1] + 1) * (b[2] - a[2] + 1);
        if span > 4096 {
            return (1..=self.count).collect();
        }
        let mut out: BTreeSet<u32> = self.big.iter().copied().collect();
        for x in a[0]..=b[0] {
            for y in a[1]..=b[1] {
                for z in a[2]..=b[2] {
                    if let Some(v) = self.cells.get(&[x, y, z]) {
                        out.extend(v);
                    }
                }
            }
        }
        out.into_iter().collect()
    }
}

impl GeoIndex {
    fn of(shape: &NamedShape) -> GeoIndex {
        GeoIndex {
            grids: [
                Grid::build(shape, Kind::Vertex),
                Grid::build(shape, Kind::Edge),
                Grid::build(shape, Kind::Face),
            ],
        }
    }
}

fn geo(shape: &NamedShape) -> &GeoIndex {
    shape.lazy.geo.get_or_init(|| GeoIndex::of(shape))
}

/// The elements of `kind` on the same carrier as `want` whose boxes meet
/// its, nearest first, with their scores.
fn candidates(shape: &NamedShape, kind: Kind, want: &Signature) -> Vec<(f64, u32)> {
    let tol = tolerance(want);
    let grid = &geo(shape).grids[kind as usize];
    let mut out: Vec<(f64, u32)> = grid
        .near(want.low, want.high, tol)
        .into_iter()
        .filter_map(|i| {
            let have = signature(shape, kind, i)?;
            let gap = carrier_gap(&want.carrier, &have.carrier)?;
            (gap <= tol && boxes_meet(want, &have, tol)).then(|| (score(want, &have), i))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    out
}

/// Whether an element lies where the reference saw its own: its box's
/// corners and its points within ten tolerances in all, and an edge's
/// length within as much. Sharing a carrier and a box that meets is not
/// enough: a coplanar neighbour whose box overlaps or
/// touches the old one is not where the element was.
fn lies_where(want: &Signature, have: &Signature, score: f64, tol: f64) -> bool {
    score <= 10.0 * tol
        && (want.size <= 0.0 || have.size <= 0.0 || (want.size - have.size).abs() <= 10.0 * tol)
}

/// The candidate nearest where the reference was, when every other is far
/// off (a margin of a hundred times over) or there is no other: how a
/// twin's id, given by its place among alike elements, is confirmed.
fn nearest(found: &[(f64, u32)], tol: f64) -> Option<u32> {
    match found {
        [] => None,
        [(_, i)] => Some(*i),
        [(best, i), (next, _), ..] => {
            (*best <= 10.0 * tol && *next > 100.0 * (best + tol)).then_some(*i)
        }
    }
}

/// By geometry alone: found when exactly one element lies where it was
/// (`lies_where`) and every other fit is far off (a margin of a hundred
/// times over); ambiguous when several lie there; lost when none does,
/// however many share its carrier nearby.
fn by_geometry(reference: &Reference, shape: &NamedShape, found: &[(f64, u32)]) -> Verdict {
    let want = &reference.signature;
    let Some(&(best, i)) = found.first() else {
        return Verdict::Lost;
    };
    let tol = tolerance(want);
    let lies =
        signature(shape, reference.kind, i).is_some_and(|have| lies_where(want, &have, best, tol));
    if !lies {
        return Verdict::Lost;
    }
    let mut close: Vec<u32> = found
        .iter()
        .filter(|(s, _)| *s <= 100.0 * (best + tol))
        .map(|(_, j)| *j)
        .collect();
    if close.len() == 1 {
        Verdict::Found(i)
    } else {
        close.sort_unstable();
        Verdict::Ambiguous(close)
    }
}

/// How far a lost edge's path may have moved for [`end_to_end`] to follow it:
/// a hundredth of its length, a tenth of a millimetre at most.
const PATH_MOVED: f64 = 0.01;
const PATH_MOVED_MOST: f64 = 0.1;
/// The most edges one is followed into end to end.
const PATH_EDGES: usize = 8;

/// The edges that run end to end where a lost edge ran: the
/// surface beside it made again with a boundary of its own meeting it splits
/// it with nothing in the derivation table to say so, since neither piece
/// came from it. Two or more edges of its kind of curve, from where it began
/// to where it ended, inside its box, as long as it in all and passing its
/// middle, each within [`PATH_MOVED`]; and only where there is one such way
/// round. In order along it. One edge alone there is [`by_geometry`]'s to
/// find, and a closed edge has no ends to go by.
fn end_to_end(reference: &Reference, shape: &NamedShape) -> Vec<u32> {
    let want = &reference.signature;
    let &[middle, start, end] = want.points.as_slice() else {
        return vec![];
    };
    let tol = (want.size * PATH_MOVED).min(PATH_MOVED_MOST);
    if reference.kind != Kind::Edge || tol <= 0.0 || dist(start, end) <= 4.0 * tol {
        return vec![];
    }
    let t = &shape.topology;
    // the edges of its kind within its box: each with its ends and length
    let within: Vec<(u32, [u32; 2], f64)> = geo(shape).grids[Kind::Edge as usize]
        .near(want.low, want.high, tol)
        .into_iter()
        .filter_map(|i| {
            let have = signature(shape, Kind::Edge, i)?;
            carrier_gap(&want.carrier, &have.carrier)?;
            let inside = (0..3)
                .all(|k| have.low[k] >= want.low[k] - tol && have.high[k] <= want.high[k] + tol);
            let e = t.edges.get(i as usize - 1)?;
            let ends = [e.first_vertex, e.last_vertex];
            (inside && !ends.contains(&0) && ends[0] != ends[1]).then_some((i, ends, e.length))
        })
        .collect();
    let at = |v: u32| t.vertices[v as usize - 1];
    let mut begin: Vec<u32> = within
        .iter()
        .flat_map(|(_, ends, _)| *ends)
        .filter(|v| dist(at(*v), start) <= tol)
        .collect();
    begin.sort_unstable();
    begin.dedup();
    // whether a way of these edges passes the middle where it is half done
    let passes = |edges: &[u32]| {
        let mut left = want.size / 2.0;
        for &i in edges {
            let e = &t.edges[i as usize - 1];
            if left <= e.length + tol {
                // no further from it than the way along to it, nor from the
                // edge's own middle
                let along = (left - e.length / 2.0).abs();
                return dist(e.middle, middle) <= along + tol;
            }
            left -= e.length;
        }
        false
    };
    let mut only: Option<Vec<u32>> = None;
    // each way so far: its edges, the vertices passed, its length
    let mut todo: Vec<(Vec<u32>, Vec<u32>, f64)> =
        begin.into_iter().map(|v| (vec![], vec![v], 0.0)).collect();
    while let Some((edges, passed, long)) = todo.pop() {
        let last = passed[passed.len() - 1];
        if edges.len() > 1
            && dist(at(last), end) <= tol
            && (long - want.size).abs() <= tol
            && passes(&edges)
        {
            if only.is_some() {
                return vec![];
            }
            only = Some(edges);
            continue;
        }
        if edges.len() == PATH_EDGES {
            continue;
        }
        for (i, [a, b], length) in &within {
            let next = match last {
                v if v == *a => *b,
                v if v == *b => *a,
                _ => continue,
            };
            if !passed.contains(&next) && long + length <= want.size + tol {
                let mut edges = edges.clone();
                edges.push(*i);
                let mut passed = passed.clone();
                passed.push(next);
                todo.push((edges, passed, long + length));
            }
        }
    }
    only.unwrap_or_default()
}

/// The reference, knowing the edges it was just found as end to end
/// ([`end_to_end`]) by their ids, so the next build follows it to them however
/// the shape has moved by then; none where it was found any other way.
pub(crate) fn told_its_pieces(reference: &Reference, shape: &NamedShape) -> Option<Reference> {
    let kind = reference.kind;
    let known = shape.index_of(kind, reference.id).is_some()
        || !followed(shape, kind, reference.id).is_empty()
        || (reference.lineage.iter().flatten()).any(|a| shape.index_of(kind, *a).is_some());
    if known {
        return None;
    }
    let pieces: Vec<ElementId> = end_to_end(reference, shape)
        .into_iter()
        .filter_map(|i| shape.element(kind, i).map(|e| e.id))
        .collect();
    (!pieces.is_empty()).then(|| {
        let mut out = reference.clone();
        out.lineage.insert(0, pieces);
        out
    })
}

/// Whether element `i`, which has the reference's id by its place among its
/// twins, is what the reference saw and only moved: the same thing, shifted,
/// and no twin of it is (a slot cut across a round head leaves
/// its rim in pieces, two of them told apart by place alone where the rim's
/// seam splits one, and a pick of those was lost as soon as the head moved).
/// What which way round it sits does not tell: a hole's two rims through a
/// round bar, each a loop with no way along it. Not an import read anew or a
/// mirror's halves, where another alike element can stand where the place
/// says; nor a point, which is any other shifted. Turned is not moved: it is
/// not the same shifted.
fn only_moved(reference: &Reference, shape: &NamedShape, i: u32) -> bool {
    let want = &reference.signature;
    let kind = reference.kind;
    let is = |j: u32| {
        signature(shape, kind, j).is_some_and(|have| {
            let want = shifted_onto(want, &have);
            let tol = tolerance(&want);
            carrier_gap(&want.carrier, &have.carrier).is_some_and(|gap| gap <= tol)
                && lies_where(&want, &have, score(&want, &have), tol)
        })
    };
    let Some(d) = shape.derivation.get(&reference.id) else {
        return false;
    };
    let Some(alone) = d.twin_of else {
        return false;
    };
    kind != Kind::Vertex
        && !matches!(d.role, Role::Root | Role::Image)
        && is(i)
        && !shape
            .turns()
            .twins(kind, alone)
            .iter()
            .any(|j| *j != i && is(*j))
}

/// The twin that sits the way round the reference's did ([`crate::turns`]),
/// of the same kind of geometry.
fn turned(reference: &Reference, shape: &NamedShape) -> Option<u32> {
    let j = shape.turns().find(reference.kind, reference.turn?)?;
    reference.same_kind_of_geometry(shape, j).then_some(j)
}

/// What `id` became through splits and merges, present in `shape`.
pub(crate) fn followed_of(shape: &NamedShape, kind: Kind, id: ElementId) -> Vec<u32> {
    followed(shape, kind, id)
}

fn followed(shape: &NamedShape, kind: Kind, id: ElementId) -> Vec<u32> {
    let children = shape.children();
    let mut seen: BTreeSet<ElementId> = BTreeSet::new();
    let mut todo = vec![id];
    let mut out: BTreeSet<u32> = BTreeSet::new();
    while let Some(x) = todo.pop() {
        for &c in children.get(&x).map(Vec::as_slice).unwrap_or(&[]) {
            if !seen.insert(c) {
                continue;
            }
            match shape.index_of(kind, c) {
                Some(i) => {
                    out.insert(i);
                }
                None => todo.push(c),
            }
        }
    }
    out.into_iter().collect()
}

/// `reference` on `shape` by its id alone: the element with it, or what it was
/// split or merged into; lost where neither is there, or where the id was told
/// from a twin's by place. For looking on a body the reference was not taken
/// from, where an element that only lies alike is another one.
pub(crate) fn by_id(reference: &Reference, shape: &NamedShape) -> Verdict {
    let kind = reference.kind;
    if let Some(i) = shape.index_of(kind, reference.id) {
        return match shape.element(kind, i) {
            Some(e) if !e.ambiguous => Verdict::Kept(i),
            _ => Verdict::Lost,
        };
    }
    match followed(shape, kind, reference.id) {
        pieces if pieces.is_empty() => Verdict::Lost,
        pieces => Verdict::Followed(pieces),
    }
}

pub(crate) fn resolve_one(reference: &Reference, shape: &NamedShape) -> Verdict {
    let kind = reference.kind;
    if let Some(i) = shape.index_of(kind, reference.id) {
        let element = shape.element(kind, i).copied();
        if !element.is_some_and(|e| e.ambiguous) {
            return if reference.same_kind_of_geometry(shape, i) {
                Verdict::Kept(i)
            } else {
                Verdict::Changed(i)
            };
        }
        // a twin told apart only by where it was: the one that sits the same
        // way round, wherever it is now
        if let Some(j) = turned(reference, shape) {
            return match j == i {
                true => Verdict::Kept(i),
                false => Verdict::Found(j),
            };
        }
        // else believed where the geometry picks it out among its alike
        // elements too; else what lies where it was
        let found = candidates(shape, kind, &reference.signature);
        if nearest(&found, tolerance(&reference.signature)) == Some(i) {
            return Verdict::Kept(i);
        }
        return match by_geometry(reference, shape, &found) {
            Verdict::Found(j) if j == i => Verdict::Kept(i),
            Verdict::Lost if only_moved(reference, shape, i) => Verdict::Kept(i),
            other => other,
        };
    }
    let pieces = followed(shape, kind, reference.id);
    if !pieces.is_empty() {
        return Verdict::Followed(pieces);
    }
    // a twin told apart by where it was has another id where they lie
    // otherwise
    if let Some(j) = turned(reference, shape) {
        return Verdict::Found(j);
    }
    // what it was split or merged from, themselves again: an edit undid
    // the split or the merge (the nearest generation with any back)
    for generation in &reference.lineage {
        let mut back: Vec<u32> = generation
            .iter()
            .filter_map(|a| shape.index_of(kind, *a))
            .collect();
        if !back.is_empty() {
            back.sort_unstable();
            back.dedup();
            return Verdict::Followed(back);
        }
    }
    let found = candidates(shape, kind, &reference.signature);
    let near = by_geometry(reference, shape, &found);
    // its id changed with what it touches, and it moved
    if !matches!(near, Verdict::Found(_))
        && let (Some(beside), Some(kin)) = (&reference.beside, reference.lineage.first())
        && let Some(i) = crate::beside::find(shape, beside, kin)
    {
        return Verdict::Found(i);
    }
    match near {
        Verdict::Lost => {
            let mut pieces = end_to_end(reference, shape);
            pieces.sort_unstable();
            match pieces.is_empty() {
                true => Verdict::Lost,
                false => Verdict::Followed(pieces),
            }
        }
        other => other,
    }
}
