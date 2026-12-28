//! Which body each piece is, where a feature leaves several of one: the
//! regions of a sketch extruded apart, a body cut in two, a pattern's loose
//! copies, faces offset in sets that do not touch.
//!
//! Each piece is told by what it was made from, never by its place in the
//! shape OCCT hands back. That order follows sizes and
//! positions, so a change of a dimension put two pieces the other way round:
//! each took the other's id, and with it its name, its material and every
//! edge and face later features had picked on it.
//!
//! - A piece cut off a body that was there before is told by what cut it: the
//!   side of the cutter it is on ([`Side`]), or which of the walls the feature
//!   cut are its own. A cut moved past a hole or a notch gives those faces to
//!   the piece beside, so the faces of the body itself do not say which piece
//!   is which: told by them, the two took each other's id.
//!   Two on the same side of it (the two prongs of a fork cut off by one plane)
//!   are told by the end farthest from the cut, which each keeps as it moves.
//! - Where the cutter does not tell, by the oldest face it has of the body (its
//!   element id, which a change of size does not change).
//!   A face on several of them (a surface older than the body, cut along: it
//!   is a side of both) tells none apart: those are told by the oldest face
//!   each alone has as well ([`shared`]).
//! - A piece the feature made is told by the first of the curves it was made
//!   from, in the order they were drawn; made from no sketch, by the first
//!   face of the feature's own shape that it has. So a region drawn later is
//!   a body after the others, and one taken away leaves the others' ids.

use crate::bodies::piece_body;
use crate::target::Target;
use cad_model::ObjectId;
use cad_topo::{Element, ElementId, IdHasher, NamedShape};
use std::collections::{HashMap, HashSet};

/// What a feature made its own solids and surfaces from, in order.
#[derive(Default)]
pub struct Sources {
    /// Each one's place, by its id; one picked and since split or drawn again
    /// has the place of what was picked under both its ids.
    rank: HashMap<ElementId, usize>,
    /// The id that names each place.
    named: Vec<ElementId>,
    /// The first of them its own shape comes from, where that shape is
    /// several pieces: the piece from it is the body under the feature's id.
    first: Option<usize>,
}

impl Sources {
    /// `curves`: its sketches' curves as they were drawn; `picks`: the faces
    /// and edges it was given, in their order, each as it was picked and as it
    /// is now; `made`: all it made of its own, as one shape.
    pub fn new(
        curves: impl IntoIterator<Item = ElementId>,
        picks: &[(Target, Target)],
        made: Option<&NamedShape>,
    ) -> Sources {
        let mut out = Sources::default();
        for id in curves {
            out.add(id, id);
        }
        for (picked, now) in picks {
            out.add(picked.reference.id, now.reference.id);
        }
        if let Some(made) = made {
            // after them all: only what comes from none is told by its faces
            for f in made.faces.iter() {
                out.add(f.id, f.id);
            }
            if made.shape.solids() != 1 {
                out.first = out.least(made).map(|(rank, _)| rank);
            }
        }
        out
    }

    /// A source after those there, unless it is one of them.
    fn add(&mut self, id: ElementId, now: ElementId) {
        let next = self.named.len();
        let place = *self.rank.entry(id).or_insert(next);
        if place == next {
            self.named.push(id);
        }
        self.rank.entry(now).or_insert(place);
    }

    /// The first of the sources `shape` comes from, through every split and
    /// merge since: its place among them, and which it is.
    fn least(&self, shape: &NamedShape) -> Option<(usize, ElementId)> {
        let of = [&shape.faces, &shape.edges];
        let ids = of.into_iter().flat_map(|of| of.iter().map(|e| e.id));
        self.least_of(shape, ids)
    }

    /// [`Sources::least`] of these elements of `shape` alone.
    pub(crate) fn least_of(
        &self,
        shape: &NamedShape,
        ids: impl IntoIterator<Item = ElementId>,
    ) -> Option<(usize, ElementId)> {
        if self.rank.is_empty() {
            return None;
        }
        let mut todo: Vec<ElementId> = ids.into_iter().collect();
        let mut seen: HashSet<ElementId> = todo.iter().copied().collect();
        let mut best: Option<usize> = None;
        while let Some(id) = todo.pop() {
            if let Some(&rank) = self.rank.get(&id)
                && best.is_none_or(|b| rank < b)
            {
                best = Some(rank);
            }
            if let Some(d) = shape.derivation.get(&id) {
                todo.extend(d.sources.iter().filter(|s| seen.insert(**s)));
            }
        }
        best.map(|rank| (rank, self.named[rank]))
    }

    /// What `feature` cut `shape` off by: each of its sources that made a wall
    /// `shape` has, in order.
    fn walls(&self, feature: u64, shape: &NamedShape) -> Vec<Side> {
        let made = shape.faces.iter().filter(|f| f.made_by == feature);
        let mut out: Vec<Side> = made
            .filter_map(|f| self.least_of(shape, [f.id]))
            .map(|(rank, by)| Side {
                rank,
                front: false,
                by,
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Whether a body under the feature's own id is made from the first of
    /// its sources. Where the feature's first piece went into another body
    /// (an added region that touches one), the piece left is not the
    /// feature's own body: it has the id it has beside the first.
    pub(crate) fn is_first(&self, shape: &NamedShape) -> bool {
        match self.first {
            Some(first) => self.least(shape).is_none_or(|(rank, _)| rank == first),
            None => true,
        }
    }

    /// The id a body the feature made has beside its first one's.
    pub(crate) fn apart(&self, feature: u64, body: ObjectId, shape: &NamedShape) -> ObjectId {
        let key = self
            .least(shape)
            .map(|(_, id)| id)
            .or_else(|| oldest(shape, None).map(|e| e.id));
        key.map_or(body, |key| piece_body(feature, body, key))
    }
}

/// A side of one of the things that cut a body: a piece keeps its own however
/// the cut moves across the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Side {
    /// The cutter's place among them: a sketch's in the order drawn.
    pub rank: usize,
    /// In front of it, not behind.
    pub front: bool,
    /// What names the cutter.
    pub by: ElementId,
}

impl Side {
    fn key(sides: &[Side]) -> ElementId {
        let mut h = IdHasher::new("piece.side");
        for s in sides {
            h.id(s.by).number(s.front as u64);
        }
        h.finish()
    }
}

/// A piece, and what tells it from the others of its body: the same in every
/// build while what it was made from is there.
pub(crate) struct Piece {
    pub shape: NamedShape,
    pub key: ElementId,
    /// Its place among the pieces as they were given.
    pub at: usize,
}

/// The face of `shape` to tell it by: one that is no twin told by place
/// alone, the earliest feature's, then by id. `not`: none of that feature's.
fn oldest(shape: &NamedShape, not: Option<u64>) -> Option<Element> {
    shape
        .faces
        .iter()
        .filter(|f| not != Some(f.made_by))
        .min_by_key(|f| (f.ambiguous, f.made_by, f.id))
        .copied()
}

/// The pieces `feature` left of one body, in an order that does not change
/// with their sizes, each with its key. `own`: the body is one it made, not
/// one there before it. `sides`: of each piece, the sides of the cutters it is
/// on, where the feature knows them; else the walls it cut tell.
pub(crate) fn told(
    feature: u64,
    own: bool,
    pieces: Vec<NamedShape>,
    sources: &Sources,
    sides: Option<Vec<Vec<Side>>>,
) -> Vec<Piece> {
    let mut sides = sides.unwrap_or_else(|| {
        let of = |p| {
            if own {
                vec![]
            } else {
                sources.walls(feature, p)
            }
        };
        pieces.iter().map(of).collect()
    });
    // one that no cutter tells: none is told so
    if sides.iter().any(|s| s.is_empty()) {
        sides.iter_mut().for_each(|s| s.clear());
    }
    // what orders each: a body's own faces before what the feature made
    type Place = (bool, usize, bool, u64, ElementId);
    let mut placed: Vec<(Place, Option<ElementId>, usize, NamedShape)> = pieces
        .into_iter()
        .enumerate()
        .map(|(at, shape)| {
            let before = (!own).then(|| oldest(&shape, Some(feature))).flatten();
            if let Some(e) = before {
                return ((false, 0, e.ambiguous, e.made_by, e.id), None, at, shape);
            }
            let from = sources.least(&shape);
            let face = oldest(&shape, None);
            let place = (
                true,
                from.map_or(usize::MAX, |(rank, _)| rank),
                face.is_some_and(|e| e.ambiguous),
                0,
                face.map_or(ElementId(0), |e| e.id),
            );
            (place, from.map(|(_, id)| id), at, shape)
        })
        .collect();
    // of several with one face to be told by, what tells each
    let own = shared(placed.iter().map(|((.., face), from, at, shape)| {
        let told_by = from.is_none().then_some(*face);
        (told_by, *at, shape)
    }));
    let ends = far_ends(feature, &sides, placed.iter().map(|(.., at, s)| (*at, s)));
    placed.sort_by(|(a, _, i, _), (b, _, j, _)| {
        let by_face = |place, at| (ends.get(at), place, own.get(at).copied());
        (sides[*i].cmp(&sides[*j])).then_with(|| by_face(*a, i).cmp(&by_face(*b, j)))
    });
    let mut used: HashSet<ElementId> = HashSet::new();
    let mut told_by: HashSet<ElementId> = HashSet::new();
    let mut keys: HashSet<ElementId> = HashSet::new();
    placed
        .into_iter()
        .map(|((.., face), from, at, shape)| {
            // two from the one curve (a region a body cuts in two): the
            // second by its face too
            let both = |a, b| IdHasher::new("piece").id(a).id(b).finish();
            let key = match (from, own.get(&at)) {
                (None, Some((.., own))) => both(face, *own),
                (None, None) => face,
                (Some(from), _) if used.insert(from) => from,
                (Some(from), _) => both(from, face),
            };
            // the first side it is on that no piece before it was told by, so
            // one more cutter leaves the ids of the pieces it does not touch;
            // else all of them, and its face where another has the same
            let of = &sides[at];
            let key = match of
                .iter()
                .map(|s| Side::key(&[*s]))
                .find(|k| !told_by.contains(k))
            {
                _ if of.is_empty() => key,
                Some(side) => side,
                None if !told_by.contains(&Side::key(of)) => Side::key(of),
                None => both(Side::key(of), ends.get(&at).map_or(key, |(.., id)| *id)),
            };
            told_by.insert(key);
            // never two of one key: each is a body's id
            let mut key = key;
            while !keys.insert(key) {
                key = IdHasher::new("piece.again").id(key).finish();
            }
            Piece { shape, key, at }
        })
        .collect()
}

/// Of the pieces the same `sides` tell, each with its face farthest from the cut
/// ([`far_end`]). None where the cut is not flat, or two would have the same.
fn far_ends<'a>(
    feature: u64,
    sides: &[Vec<Side>],
    pieces: impl Iterator<Item = (usize, &'a NamedShape)>,
) -> HashMap<usize, (bool, u64, ElementId)> {
    let mut alike: HashMap<&[Side], Vec<(usize, &NamedShape)>> = HashMap::new();
    for (at, shape) in pieces.filter(|(at, _)| !sides[*at].is_empty()) {
        alike.entry(&sides[at]).or_default().push((at, shape));
    }
    let mut out = HashMap::new();
    for of in alike.into_values().filter(|of| of.len() > 1) {
        let ends = of.iter().map(|(at, s)| Some((*at, far_end(feature, s)?)));
        let Some(ends) = ends.collect::<Option<HashMap<_, _>>>() else {
            continue;
        };
        if ends.values().collect::<HashSet<_>>().len() == of.len() {
            out.extend(ends);
        }
    }
    out
}

/// The face of `shape` that keeps farthest from the flat face `feature` cut it
/// off by: it stays with the piece wherever the cut moves to, until the cut
/// reaches it.
fn far_end(feature: u64, shape: &NamedShape) -> Option<(bool, u64, ElementId)> {
    const PLANE: u8 = 0;
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let t = &shape.topology;
    let mut cuts = (shape.faces.iter().zip(&t.faces))
        .filter(|(e, _)| e.made_by == feature)
        .map(|(_, f)| f);
    let cut = cuts.next()?;
    let flat =
        |f: &cad_occt::FaceInfo| f.surface == PLANE && dot(f.direction, cut.direction) > 1.0 - 1e-9;
    if !flat(cut) || !cuts.all(flat) {
        return None;
    }
    // how near the cut each face comes: the cut moved, all it does not reach
    // are as much nearer or farther, so the farthest stays the farthest
    let off = |p: [f64; 3]| dot(cut.location, cut.direction) - dot(p, cut.direction);
    let near = |i: usize| {
        let edges = t.edges_of_face(i as u32 + 1).iter();
        edges
            .map(|e| &t.edges[*e as usize - 1])
            .flat_map(|e| [e.start, e.middle, e.end])
            .map(off)
            .fold(f64::INFINITY, f64::min)
    };
    let near: Vec<f64> = (0..t.faces.len()).map(near).collect();
    let far = near.iter().copied().filter(|d| d.is_finite());
    let far = far.fold(0.0, f64::max);
    (shape.faces.iter().zip(&near))
        .filter(|(_, d)| **d > far - 1e-6 * far.max(1.0))
        .map(|(e, _)| (e.ambiguous, e.made_by, e.id))
        .min()
}

/// Of the pieces told by one face, each with the first face that it alone has,
/// by its place among the pieces as they were given: what orders those and tells
/// them apart, the same however big each is.
fn shared<'a>(
    pieces: impl Iterator<Item = (Option<ElementId>, usize, &'a NamedShape)>,
) -> HashMap<usize, (bool, u64, ElementId)> {
    let pieces: Vec<_> = pieces.collect();
    let mut told_by: HashMap<ElementId, usize> = HashMap::new();
    for face in pieces.iter().filter_map(|(face, ..)| *face) {
        *told_by.entry(face).or_default() += 1;
    }
    if told_by.values().all(|n| *n < 2) {
        return HashMap::new();
    }
    let mut on: HashMap<ElementId, usize> = HashMap::new();
    for (.., shape) in &pieces {
        let of: HashSet<ElementId> = shape.faces.iter().map(|f| f.id).collect();
        for id in of {
            *on.entry(id).or_default() += 1;
        }
    }
    pieces
        .iter()
        .filter(|(face, ..)| face.is_some_and(|f| told_by[&f] > 1))
        .filter_map(|(_, at, shape)| {
            let alone = shape.faces.iter().filter(|f| on[&f.id] == 1);
            let first = alone.map(|f| (f.ambiguous, f.made_by, f.id)).min()?;
            Some((*at, first))
        })
        .collect()
}
