//! Which edge an edge is, by what it runs between.
//!
//! Pieces of one edge, and edges two faces meet along more than once, are told
//! apart by what they touch ([`crate::twins`], a split's id), so an edit that
//! only splits or joins something beside them gives each another id. A handle
//! swept into a mug's side: where the two meet is a ring in pieces, and the
//! handle's end coming through into the inside, far from the ring, splits the
//! handle's face, and every piece of the ring has another id.
//! Each is where it was all the same: between the same two faces, from the same
//! edge to the same edge.
//!
//! A reference to such an edge keeps that ([`Beside`]): the two faces, and the
//! edges it meets where it begins and where it ends, in the way the one face's
//! boundary runs along it. It is kept only where it tells the edge from every
//! other as it was taken, and believed only where all of it is still there, as
//! itself or as its pieces, and one edge alone fits it. Its own twins are left
//! out of it, their ids changing as its own does, and so is what is told from
//! its twins by place.

use crate::id::ElementId;
use crate::matcher::followed_of;
use crate::named::{NamedShape, Role};
use crate::reference::lineage_step;
use cad_occt::Kind;
use serde::{Deserialize, Serialize};

/// An element beside an edge: its id and, where it is a piece of one that was
/// split and any piece of it would say as much, the id of that one: what it is
/// again once the edit is taken back.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Near {
    pub id: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<ElementId>,
}

/// What an edge runs between.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beside {
    /// The face whose boundary says which way it runs.
    pub along: Near,
    /// The face on its other side.
    pub across: Near,
    /// The edges it meets where it begins, and where it ends.
    pub from: Vec<Near>,
    pub to: Vec<Near>,
}

/// The most edges met at one end that are kept: a point where more meet (a
/// cone's of many ribs) says nothing worth its room.
const MOST: usize = 8;

/// A [`Beside`]'s elements in a shape: what each could be there.
struct There {
    along: Vec<u32>,
    across: Vec<u32>,
    from: Vec<Vec<u32>>,
    to: Vec<Vec<u32>>,
}

impl Near {
    /// What it is in `shape`: itself, or its pieces; else what it was a piece
    /// of, or the pieces of that.
    fn there(self, shape: &NamedShape, kind: Kind) -> Vec<u32> {
        let of = |id: ElementId| match shape.index_of(kind, id) {
            Some(i) => vec![i],
            None => followed_of(shape, kind, id),
        };
        let own = of(self.id);
        match (own.is_empty(), self.of) {
            (true, Some(whole)) => of(whole),
            _ => own,
        }
    }

    /// Everything it could come to be, in the shape it was taken from.
    fn at_most(self, shape: &NamedShape, kind: Kind) -> Vec<u32> {
        let mut out = self.there(shape, kind);
        if let Some(whole) = self.of {
            out.extend(followed_of(shape, kind, whole));
        }
        out
    }
}

impl Beside {
    /// Every element of it: its kind, itself.
    fn each(&mut self) -> impl Iterator<Item = &mut Near> {
        [&mut self.along, &mut self.across]
            .into_iter()
            .chain(&mut self.from)
            .chain(&mut self.to)
    }

    fn read(&self, at: impl Fn(Near, Kind) -> Vec<u32>) -> There {
        let edges = |list: &[Near]| list.iter().map(|n| at(*n, Kind::Edge)).collect();
        There {
            along: at(self.along, Kind::Face),
            across: at(self.across, Kind::Face),
            from: edges(&self.from),
            to: edges(&self.to),
        }
    }
}

/// The way the boundary of face `f` runs along edge `e`: the vertices it comes
/// from and goes to. None for a seam or a closed edge.
fn runs(shape: &NamedShape, f: u32, e: u32) -> Option<(u32, u32)> {
    let (_, way) = shape
        .topology
        .boundary_of_face(f)
        .find(|(edge, _)| *edge == e)?;
    way.filter(|(from, to)| from != to)
}

/// The edges of `shape` that came of what `kin` names and fit `there`.
fn fitting(shape: &NamedShape, there: &There, kin: &[ElementId]) -> Vec<u32> {
    let t = &shape.topology;
    // one that fits meets the first of these: looked for round it alone
    let Some(first) = there.from.first().or(there.to.first()) else {
        return vec![];
    };
    let mut near: Vec<u32> = first
        .iter()
        .filter_map(|&e| t.edges.get(e as usize - 1))
        .flat_map(|e| [e.first_vertex, e.last_vertex])
        .filter(|&v| v > 0)
        .flat_map(|v| t.edges_of_vertex(v).iter().copied())
        .collect();
    near.sort_unstable();
    near.dedup();
    let meets = |v: u32, all: &[Vec<u32>]| {
        let edges = t.edges_of_vertex(v);
        all.iter().all(|one| one.iter().any(|e| edges.contains(e)))
    };
    near.retain(|&x| {
        let &[a, b] = t.faces_of_edge(x) else {
            return false;
        };
        let along = [(a, b), (b, a)].into_iter().any(|(f, g)| {
            there.along.contains(&f)
                && there.across.contains(&g)
                && runs(shape, f, x)
                    .is_some_and(|(from, to)| meets(from, &there.from) && meets(to, &there.to))
        });
        along
            && (shape.element(Kind::Edge, x))
                .is_some_and(|e| lineage_step(shape, e.id).any(|id| kin.contains(&id)))
    });
    near
}

/// What edge `index` runs between, where that tells it from every other edge of
/// `shape` that came of what it came of; none for one with an id of its own
/// making (no twin, no piece of another), which nothing beside it changes.
pub(crate) fn of(shape: &NamedShape, index: u32) -> Option<Beside> {
    let t = &shape.topology;
    let id = shape.element(Kind::Edge, index)?.id;
    // an import's elements are their geometry's, as `crate::turns` has it
    if shape.derivation.get(&id)?.role == Role::Root {
        return None;
    }
    let kin: Vec<ElementId> = lineage_step(shape, id).collect();
    if kin.is_empty() {
        return None;
    }
    let &[a, b] = t.faces_of_edge(index) else {
        return None;
    };
    // the face with the shorter boundary: found along it sooner
    let long = |f: u32| (t.edges_of_face(f).len(), shape.faces[f as usize - 1].id);
    let (f, g) = if long(a) <= long(b) { (a, b) } else { (b, a) };
    let (from, to) = runs(shape, f, index)?;
    let near = |id: ElementId| Near { id, of: None };
    let face = |f: u32| {
        let e = shape.faces[f as usize - 1];
        (!e.ambiguous).then(|| near(e.id))
    };
    let edges = |v: u32| -> Option<Vec<Near>> {
        let mut ids: Vec<ElementId> = t
            .edges_of_vertex(v)
            .iter()
            .filter(|&&e| e != index)
            .map(|&e| shape.edges[e as usize - 1])
            .filter(|e| !e.ambiguous && !lineage_step(shape, e.id).any(|id| kin.contains(&id)))
            .map(|e| e.id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        (ids.len() <= MOST).then(|| ids.into_iter().map(near).collect())
    };
    let mut out = Beside {
        along: face(f)?,
        across: face(g)?,
        from: edges(from)?,
        to: edges(to)?,
    };
    let alone = |b: &Beside| {
        let there = b.read(|n, kind| n.at_most(shape, kind));
        fitting(shape, &there, &kin) == [index]
    };
    if !alone(&out) {
        return None;
    }
    // each that is a piece told as any piece of its whole, where that still
    // tells the edge
    for k in 0..2 + out.from.len() + out.to.len() {
        let mut wider = out.clone();
        let one = wider.each().nth(k)?;
        let split = |d: &&crate::Derivation| d.role == Role::Split;
        let Some(d) = shape.derivation.get(&one.id).filter(split) else {
            continue;
        };
        one.of = d.sources.first().copied();
        if one.of.is_some() && alone(&wider) {
            out = wider;
        }
    }
    Some(out)
}

/// The one edge of `shape` that runs between what `beside` says, of those that
/// came of what `kin` names: none where any of it is gone, or more than one
/// does.
pub(crate) fn find(shape: &NamedShape, beside: &Beside, kin: &[ElementId]) -> Option<u32> {
    let there = beside.read(|n, kind| n.there(shape, kind));
    let gone = [&there.along, &there.across]
        .into_iter()
        .chain(&there.from)
        .chain(&there.to)
        .any(|one| one.is_empty());
    if gone {
        return None;
    }
    match fitting(shape, &there, kin)[..] {
        [one] => Some(one),
        _ => None,
    }
}
