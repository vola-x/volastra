//! Which of its twins an element is, by which way round it sits.
//!
//! A twin's id is told from its twins' by where it is among them
//! ([`crate::twins`]), which moves with the geometry. What does not is which
//! way round it is: where a slot's wall meets a round head's side there are two
//! edges, of one history and one length and beside the same two faces, but the
//! wall's boundary runs up the one and down the other. A reference to a twin
//! keeps that as a mark (`Reference::turn`) beside its id, and finds its
//! element by it however the body has moved, turned or changed size, as long as
//! what touches it is the same. It names nothing: the ids are
//! as they were, a mark is worked out from a shape when a reference asks, and
//! one that is not the only one of its kind is no mark.
//!
//! The mark is colour refinement, as the twins' first step, on the boundaries
//! as they run: an ambiguous element is coloured by the id it had before it was
//! told from its twins, any other by its own; a round colours each ambiguous
//! one again by its neighbours' colours and the way the faces' boundaries run
//! past it. The first round that tells it from every other is its mark: no
//! further afield than it must, so what is changed elsewhere leaves it be.
//!
//! An import's elements have none: their ids are their geometry's, so one alike
//! put in another's place by an edit of the file would have its mark.

use crate::id::{ElementId, IdHasher};
use crate::named::{Element, NamedShape, Role, k};
use cad_occt::{Kind, Topology};
use std::collections::HashMap;

/// How far afield a mark looks: three neighbours on.
const ROUNDS: usize = 3;

/// How face and edge `(f, e)`'s boundary runs along the edge
/// (`Topology::boundary_of_face`).
type Runs = HashMap<(u32, u32), Option<(u32, u32)>>;

/// A shape's ambiguous elements' marks.
#[derive(Default)]
pub(crate) struct Turns {
    of: HashMap<(Kind, u32), ElementId>,
    by: HashMap<(Kind, ElementId), u32>,
    twins: HashMap<(Kind, ElementId), Vec<u32>>,
}

impl Turns {
    /// Element `index`'s mark, where it has one.
    pub(crate) fn of(&self, kind: Kind, index: u32) -> Option<ElementId> {
        self.of.get(&(kind, index)).copied()
    }

    /// The one element of `kind` marked `turn`.
    pub(crate) fn find(&self, kind: Kind, turn: ElementId) -> Option<u32> {
        self.by.get(&(kind, turn)).copied()
    }

    /// The elements of `kind` told from one another by place alone that were
    /// `alone` before.
    pub(crate) fn twins(&self, kind: Kind, alone: ElementId) -> &[u32] {
        self.twins.get(&(kind, alone)).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn read(shape: &NamedShape) -> Turns {
        let t = &shape.topology;
        let mut out = Turns::default();
        for kind in Kind::ALL {
            for (i, e) in shape.elements(kind).iter().enumerate() {
                if e.ambiguous && marked(shape, e) {
                    let of = out.twins.entry((kind, alone(shape, e))).or_default();
                    of.push(i as u32 + 1);
                }
            }
        }
        // none, or a file's, which have no marks
        if out.twins.is_empty() {
            return out;
        }
        let mut colours: [Vec<ElementId>; 3] = [Kind::Vertex, Kind::Edge, Kind::Face].map(|kind| {
            shape
                .elements(kind)
                .iter()
                .map(|e| if e.ambiguous { alone(shape, e) } else { e.id })
                .collect()
        });
        // how each face's boundary runs along each of its edges
        let runs: Runs = (1..=t.faces.len() as u32)
            .flat_map(|f| t.boundary_of_face(f).map(move |(e, r)| ((f, e), r)))
            .collect();
        // the colours each round gave, over all of them
        let mut seen: HashMap<(Kind, ElementId), u32> = HashMap::new();
        for _ in 0..ROUNDS {
            let mut next = colours.clone();
            let mut round: HashMap<(Kind, ElementId), Vec<u32>> = HashMap::new();
            for kind in Kind::ALL {
                for (i, e) in shape.elements(kind).iter().enumerate() {
                    if !e.ambiguous {
                        continue;
                    }
                    let index = i as u32 + 1;
                    let colour = again(t, &runs, &colours, kind, index);
                    next[k(kind)][i] = colour;
                    if marked(shape, e) {
                        round.entry((kind, colour)).or_default().push(index);
                    }
                }
            }
            for ((kind, colour), list) in round {
                if let [one] = list[..] {
                    seen.insert((kind, colour), one);
                    out.of.entry((kind, one)).or_insert(colour);
                }
            }
            colours = next;
        }
        out.by = seen;
        out
    }
}

/// The id a twin had before it was told from its twins.
fn alone(shape: &NamedShape, e: &Element) -> ElementId {
    shape
        .derivation
        .get(&e.id)
        .and_then(|d| d.twin_of)
        .unwrap_or_default()
}

/// Whether a twin's mark is worth anything: what it came from is known, and
/// was no file's.
fn marked(shape: &NamedShape, e: &Element) -> bool {
    shape
        .derivation
        .get(&e.id)
        .is_some_and(|d| d.twin_of.is_some() && d.role != Role::Root)
}

/// An element's colour a round on.
fn again(
    t: &Topology,
    runs: &Runs,
    colours: &[Vec<ElementId>; 3],
    kind: Kind,
    index: u32,
) -> ElementId {
    let c = |kind: Kind, i: u32| colours[k(kind)][i as usize - 1];
    // a run along an edge, its ends in order, or both at once where it has no
    // one way
    let ends = |e: u32, runs: Option<(u32, u32)>| -> (u64, ElementId, ElementId) {
        match runs {
            Some((from, to)) => (1, c(Kind::Vertex, from), c(Kind::Vertex, to)),
            None => {
                let i = &t.edges[e as usize - 1];
                let end = |v: u32| {
                    if v > 0 {
                        c(Kind::Vertex, v)
                    } else {
                        ElementId(0)
                    }
                };
                let (a, b) = (end(i.first_vertex), end(i.last_vertex));
                (0, a.min(b), a.max(b))
            }
        }
    };
    let runs_in = |f: u32, e: u32| runs.get(&(f, e)).copied().flatten();
    // (what, its colour, another's, another's), in an order of their own
    let mut around: Vec<(u64, ElementId, ElementId, ElementId)> = vec![];
    match kind {
        Kind::Edge => {
            for &f in t.faces_of_edge(index) {
                let (way, from, to) = ends(index, runs_in(f, index));
                around.push((way, c(Kind::Face, f), from, to));
            }
            if t.faces_of_edge(index).is_empty() {
                let (way, from, to) = ends(index, None);
                around.push((way, ElementId(0), from, to));
            }
        }
        Kind::Vertex => {
            for &e in t.edges_of_vertex(index) {
                for &f in t.faces_of_edge(e) {
                    let at = match runs_in(f, e) {
                        Some((from, to)) if from == to => 2,
                        Some((from, _)) if from == index => 3,
                        Some(_) => 4,
                        None => 5,
                    };
                    around.push((at, c(Kind::Edge, e), c(Kind::Face, f), ElementId(0)));
                }
            }
        }
        Kind::Face => {
            for (e, runs) in t.boundary_of_face(index) {
                let (way, from, to) = ends(e, runs);
                around.push((way, c(Kind::Edge, e), from, to));
                for &f in t.faces_of_edge(e) {
                    if f != index {
                        around.push((6, c(Kind::Edge, e), c(Kind::Face, f), ElementId(0)));
                    }
                }
            }
        }
    }
    around.sort_unstable();
    let mut h = IdHasher::new("twin.turn");
    h.id(c(kind, index)).number(around.len() as u64);
    for (way, a, b, d) in around {
        h.number(way).id(a).id(b).id(d);
    }
    h.finish()
}
