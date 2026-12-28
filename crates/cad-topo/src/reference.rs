//! References to elements, and what they find in a later result.

use crate::beside::Beside;
use crate::id::ElementId;
use crate::named::{NamedShape, Role};
use cad_occt::Kind;
use serde::{Deserialize, Serialize};

/// What an element lies on, in a form that does not depend on how OCCT
/// parametrises it: a plane by its unit normal (out of the material) and
/// offset, a line by its direction (sign fixed) and its point nearest the
/// origin, a circle by its centre, axis (sign fixed) and radius.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Carrier {
    Plane {
        normal: [f64; 3],
        offset: f64,
    },
    Cylinder {
        axis: [f64; 3],
        point: [f64; 3],
        radius: f64,
    },
    Cone {
        axis: [f64; 3],
        apex: [f64; 3],
        radius: f64,
    },
    Sphere {
        centre: [f64; 3],
        radius: f64,
    },
    Torus {
        axis: [f64; 3],
        centre: [f64; 3],
        radius: f64,
    },
    Line {
        direction: [f64; 3],
        point: [f64; 3],
    },
    Circle {
        centre: [f64; 3],
        axis: [f64; 3],
        radius: f64,
    },
    Point {
        at: [f64; 3],
    },
    /// Anything else, by OCCT's type number (a B-spline, an ellipse ...):
    /// told apart by its box and points alone.
    Other {
        kind: u8,
        code: u8,
    },
}

/// An element's geometry, kept with a reference so it can be found again
/// and checked: its carrier, its box, points on it, and its size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signature {
    pub carrier: Carrier,
    pub low: [f64; 3],
    pub high: [f64; 3],
    /// Points on it: a face's centre, an edge's middle and ends, a vertex.
    pub points: Vec<[f64; 3]>,
    /// A face's area, an edge's length (0 for a vertex).
    #[serde(default)]
    pub size: f64,
}

/// A reference to an element: what it is, its id and its geometry when it
/// was taken, and what it was split or merged from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    pub kind: Kind,
    pub id: ElementId,
    pub signature: Signature,
    /// The ids its element was split or merged from, a generation each,
    /// nearest first (the derivation table's, when it was taken): an edit
    /// that undoes the split or the merge makes them themselves again,
    /// and the reference is followed back to them, not left to geometry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lineage: Vec<Vec<ElementId>>,
    /// A twin's: which of its twins it is, by which way round it sits
    /// ([`crate::turns`]): what its id, told from theirs by place alone, does
    /// not say once it has moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<ElementId>,
    /// An edge's, told from its twins or from the other pieces of what was
    /// split: what it runs between ([`Beside`]), as its id changes with what
    /// it touches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<Box<Beside>>,
}

/// The one generation of [`lineage`]: what `id` was split or merged from, and
/// a twin's id before it was told from its twins.
pub(crate) fn lineage_step(
    shape: &NamedShape,
    id: ElementId,
) -> impl Iterator<Item = ElementId> + '_ {
    shape.derivation.get(&id).into_iter().flat_map(|d| {
        let from = if matches!(d.role, Role::Split | Role::Merged) {
            d.sources.as_slice()
        } else {
            &[]
        };
        from.iter().copied().chain(d.twin_of)
    })
}

/// How many generations of splits and merges a reference keeps.
const LINEAGE_DEPTH: usize = 8;

/// What `id` was split or merged from in `shape`'s derivation table, a
/// generation each, nearest first; a twin's id before it was told from its
/// twins counts as what it came from.
pub fn lineage(shape: &NamedShape, id: ElementId) -> Vec<Vec<ElementId>> {
    let mut out: Vec<Vec<ElementId>> = vec![];
    let mut seen: std::collections::BTreeSet<ElementId> = [id].into();
    let mut frontier = vec![id];
    while out.len() < LINEAGE_DEPTH {
        let mut next: Vec<ElementId> = frontier
            .iter()
            .flat_map(|x| lineage_step(shape, *x))
            .filter(|s| seen.insert(*s))
            .collect();
        if next.is_empty() {
            break;
        }
        next.sort_unstable();
        out.push(next.clone());
        frontier = next;
    }
    out
}

/// What a reference finds in a result (cad-topo's resolution). Never a
/// guess: where several elements could be it, it says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The element with its id: the same element, wherever it moved.
    Kept(u32),
    /// It was split, or merged into another: these are what it became.
    Followed(Vec<u32>),
    /// Its id is gone, but exactly one element lies where it was, with no
    /// other close.
    Found(u32),
    /// Its id is gone and more than one element fits: these.
    Ambiguous(Vec<u32>),
    /// Nothing is where it was.
    Lost,
    /// Its id is there, but it is another kind of thing now (a plane
    /// become a cylinder): the verify step's word.
    Changed(u32),
}

impl Verdict {
    /// The element it resolves to, when it resolves to one.
    pub fn one(&self) -> Option<u32> {
        match self {
            Verdict::Kept(i) | Verdict::Found(i) | Verdict::Changed(i) => Some(*i),
            Verdict::Followed(v) if v.len() == 1 => Some(v[0]),
            _ => None,
        }
    }

    /// The elements it resolves to: one, or a split element's pieces.
    pub fn all(&self) -> Vec<u32> {
        match self {
            Verdict::Kept(i) | Verdict::Found(i) | Verdict::Changed(i) => vec![*i],
            Verdict::Followed(v) => v.clone(),
            _ => vec![],
        }
    }

    pub fn word(&self) -> &'static str {
        match self {
            Verdict::Kept(_) => "kept",
            Verdict::Followed(_) => "followed",
            Verdict::Found(_) => "found",
            Verdict::Ambiguous(_) => "ambiguous",
            Verdict::Lost => "lost",
            Verdict::Changed(_) => "changed",
        }
    }
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(crate) fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// A direction whose sign is fixed: its first component that is not zero
/// is positive.
fn signless(d: [f64; 3]) -> [f64; 3] {
    let first = d.iter().copied().find(|x| x.abs() > 1e-12).unwrap_or(0.0);
    if first < 0.0 { scale(d, -1.0) } else { d }
}

/// A line's point nearest the origin.
fn foot(point: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    sub(point, scale(direction, dot(point, direction)))
}

/// Element `index` (1-based) of `kind` of `shape`, as a reference keeps it.
pub fn signature(shape: &NamedShape, kind: Kind, index: u32) -> Option<Signature> {
    let t = &shape.topology;
    let i = (index as usize).checked_sub(1)?;
    Some(match kind {
        Kind::Face => {
            let f = t.faces.get(i)?;
            let carrier = match f.surface {
                0 => Carrier::Plane {
                    normal: f.direction,
                    offset: dot(f.direction, f.location),
                },
                1 => {
                    let axis = signless(f.direction);
                    Carrier::Cylinder {
                        axis,
                        point: foot(f.location, axis),
                        radius: f.radius,
                    }
                }
                2 => Carrier::Cone {
                    axis: signless(f.direction),
                    apex: f.location,
                    radius: f.radius,
                },
                3 => Carrier::Sphere {
                    centre: f.location,
                    radius: f.radius,
                },
                4 => Carrier::Torus {
                    axis: signless(f.direction),
                    centre: f.location,
                    radius: f.radius,
                },
                code => Carrier::Other {
                    kind: Kind::Face as u8,
                    code,
                },
            };
            Signature {
                carrier,
                low: f.low,
                high: f.high,
                points: vec![f.centre],
                size: f.area,
            }
        }
        Kind::Edge => {
            let e = t.edges.get(i)?;
            let carrier = match e.curve {
                0 => {
                    let direction = signless(e.direction);
                    Carrier::Line {
                        direction,
                        point: foot(e.location, direction),
                    }
                }
                1 => Carrier::Circle {
                    centre: e.location,
                    axis: signless(e.direction),
                    radius: e.radius,
                },
                code => Carrier::Other {
                    kind: Kind::Edge as u8,
                    code,
                },
            };
            Signature {
                carrier,
                low: e.low,
                high: e.high,
                points: vec![e.middle, e.start, e.end],
                size: e.length,
            }
        }
        Kind::Vertex => {
            let p = *t.vertices.get(i)?;
            Signature {
                carrier: Carrier::Point { at: p },
                low: p,
                high: p,
                points: vec![p],
                size: 0.0,
            }
        }
    })
}

/// How far apart two carriers are (mm and radians alike; `None` when they
/// are not the same kind of thing).
pub(crate) fn carrier_gap(a: &Carrier, b: &Carrier) -> Option<f64> {
    use Carrier::*;
    Some(match (a, b) {
        (
            Plane {
                normal: n1,
                offset: o1,
            },
            Plane {
                normal: n2,
                offset: o2,
            },
        ) => dist(*n1, *n2) + (o1 - o2).abs(),
        (
            Cylinder {
                axis: a1,
                point: p1,
                radius: r1,
            },
            Cylinder {
                axis: a2,
                point: p2,
                radius: r2,
            },
        ) => dist(*a1, *a2) + dist(*p1, *p2) + (r1 - r2).abs(),
        (
            Cone {
                axis: a1,
                apex: p1,
                radius: r1,
            },
            Cone {
                axis: a2,
                apex: p2,
                radius: r2,
            },
        ) => dist(*a1, *a2) + dist(*p1, *p2) + (r1 - r2).abs(),
        (
            Sphere {
                centre: c1,
                radius: r1,
            },
            Sphere {
                centre: c2,
                radius: r2,
            },
        ) => dist(*c1, *c2) + (r1 - r2).abs(),
        (
            Torus {
                axis: a1,
                centre: c1,
                radius: r1,
            },
            Torus {
                axis: a2,
                centre: c2,
                radius: r2,
            },
        ) => dist(*a1, *a2) + dist(*c1, *c2) + (r1 - r2).abs(),
        (
            Line {
                direction: d1,
                point: p1,
            },
            Line {
                direction: d2,
                point: p2,
            },
        ) => dist(*d1, *d2) + dist(*p1, *p2),
        (
            Circle {
                centre: c1,
                axis: a1,
                radius: r1,
            },
            Circle {
                centre: c2,
                axis: a2,
                radius: r2,
            },
        ) => dist(*c1, *c2) + dist(*a1, *a2) + (r1 - r2).abs(),
        (Point { at: p1 }, Point { at: p2 }) => dist(*p1, *p2),
        (Other { kind: k1, code: c1 }, Other { kind: k2, code: c2 }) if k1 == k2 && c1 == c2 => 0.0,
        _ => return None,
    })
}

/// A carrier shifted by `by`.
fn carrier_moved(c: &Carrier, by: [f64; 3]) -> Carrier {
    use Carrier::*;
    let at = |p: &[f64; 3]| [p[0] + by[0], p[1] + by[1], p[2] + by[2]];
    match c.clone() {
        Plane { normal, offset } => Plane {
            normal,
            offset: offset + dot(normal, by),
        },
        Cylinder {
            axis,
            point,
            radius,
        } => Cylinder {
            axis,
            point: foot(at(&point), axis),
            radius,
        },
        Cone { axis, apex, radius } => Cone {
            axis,
            apex: at(&apex),
            radius,
        },
        Sphere { centre, radius } => Sphere {
            centre: at(&centre),
            radius,
        },
        Torus {
            axis,
            centre,
            radius,
        } => Torus {
            axis,
            centre: at(&centre),
            radius,
        },
        Line { direction, point } => Line {
            direction,
            point: foot(at(&point), direction),
        },
        Circle {
            centre,
            axis,
            radius,
        } => Circle {
            centre: at(&centre),
            axis,
            radius,
        },
        Point { at: p } => Point { at: at(&p) },
        other @ Other { .. } => other,
    }
}

/// `want` shifted to where `have`'s box begins: what it would be had it only
/// moved, never turned or changed.
pub(crate) fn shifted_onto(want: &Signature, have: &Signature) -> Signature {
    let by = sub(have.low, want.low);
    let at = |p: &[f64; 3]| [p[0] + by[0], p[1] + by[1], p[2] + by[2]];
    Signature {
        carrier: carrier_moved(&want.carrier, by),
        low: at(&want.low),
        high: at(&want.high),
        points: want.points.iter().map(at).collect(),
        size: want.size,
    }
}

/// What counts as the same place: OCCT's confusion tolerance, scaled up
/// with the element's size.
pub(crate) fn tolerance(s: &Signature) -> f64 {
    let size = dist(s.low, s.high).max(1.0);
    1e-6 * size
}

/// Whether two boxes meet, `tol` apart at most.
pub(crate) fn boxes_meet(a: &Signature, b: &Signature, tol: f64) -> bool {
    (0..3).all(|k| a.low[k] - tol <= b.high[k] && b.low[k] - tol <= a.high[k])
}

/// How far an element is from where a reference saw it: its box's corners
/// and its points, an edge's ends taken in either order (an edge the other
/// way round is the same edge; a lower score is nearer).
pub(crate) fn score(want: &Signature, have: &Signature) -> f64 {
    let corners = dist(want.low, have.low) + dist(want.high, have.high);
    let (a, b) = (&want.points, &have.points);
    let straight: f64 = a.iter().zip(b).map(|(p, q)| dist(*p, *q)).sum();
    let points = if a.len() == 3 && b.len() == 3 {
        straight.min(dist(a[0], b[0]) + dist(a[1], b[2]) + dist(a[2], b[1]))
    } else {
        straight
    };
    corners + points
}

/// Where `reference` is on a shape it was not taken from (another body of the
/// part), by its id alone: never by lying alike.
pub fn resolve_by_id(reference: &Reference, shape: &NamedShape) -> Verdict {
    crate::matcher::by_id(reference, shape)
}

/// Where `reference` is in `shape` (cad-topo's resolution): its id first
/// (kept, or changed when it is another kind of thing now; a twin told apart
/// only by where it was is the one that sits the same way round
/// ([`crate::turns`]), else believed where its geometry agrees, or, a piece of
/// what was split, where it only moved and none of its twins fits), then what
/// it was split or merged into, then what it was split or merged from, back as
/// themselves (its lineage, nearest first), then its geometry (found when
/// exactly one element lies where it was with no other close, ambiguous when
/// several do), else, an edge, the one that runs between what it ran between
/// ([`Beside`]) or the edges that run end to end where it ran, else lost.
/// Never the first of several. Many references at once: [`resolve_all`].
pub fn resolve(reference: &Reference, shape: &NamedShape) -> Verdict {
    crate::matcher::resolve_one(reference, shape)
}

/// What an id alone finds in `shape`, kind by kind, when nothing more of
/// its element is known (a drawing's reference made in another session: only
/// its id is kept): the element with it, else what it was
/// split or merged into through the derivation table; never a guess by
/// geometry, which needs a [`Reference`]'s signature.
pub fn resolve_id(id: ElementId, shape: &NamedShape) -> Option<(Kind, Verdict)> {
    for kind in Kind::ALL {
        if let Some(i) = shape.index_of(kind, id) {
            return Some((kind, Verdict::Kept(i)));
        }
    }
    Kind::ALL.into_iter().find_map(|kind| {
        let pieces = crate::matcher::followed_of(shape, kind, id);
        (!pieces.is_empty()).then_some((kind, Verdict::Followed(pieces)))
    })
}

/// Every element of `shape` descended from `id`: the one keeping its id and
/// the pieces split off it (the derivation table's), so what is given to a
/// face stays on both pieces of it (a face's finish). None
/// where nothing descends from it.
pub fn pieces_of(id: ElementId, shape: &NamedShape) -> Option<(Kind, Vec<u32>)> {
    Kind::ALL.into_iter().find_map(|kind| {
        let mut out: Vec<u32> = shape.index_of(kind, id).into_iter().collect();
        for i in crate::matcher::followed_of(shape, kind, id) {
            if !out.contains(&i) {
                out.push(i);
            }
        }
        (!out.is_empty()).then_some((kind, out))
    })
}

/// Every reference resolved against `shape` in one pass: ids by a table,
/// splits and merges by the derivation table's index, and what is left by
/// one index of the shape's elements by carrier and box (cad-topo's bulk
/// matcher), built once for the shape however many references there are.
pub fn resolve_all(references: &[Reference], shape: &NamedShape) -> Vec<Verdict> {
    references
        .iter()
        .map(|r| crate::matcher::resolve_one(r, shape))
        .collect()
}

impl Reference {
    /// A reference to element `index` of `kind` of `shape`.
    pub fn to(shape: &NamedShape, kind: Kind, index: u32) -> Option<Reference> {
        let e = shape.element(kind, index)?;
        Some(Reference {
            kind,
            id: e.id,
            signature: signature(shape, kind, index)?,
            lineage: lineage(shape, e.id),
            turn: (e.ambiguous)
                .then(|| shape.turns().of(kind, index))
                .flatten(),
            beside: (kind == Kind::Edge)
                .then(|| crate::beside::of(shape, index).map(Box::new))
                .flatten(),
        })
    }

    /// It, told the ids of the edges it was found as end to end in `shape`,
    /// where nothing but where it ran says so: kept with it, it
    /// is followed to them by id from then on. None where it was found any
    /// other way.
    pub fn told_its_pieces(&self, shape: &NamedShape) -> Option<Reference> {
        crate::matcher::told_its_pieces(self, shape)
    }

    /// Whether the element it resolves to in `shape` is what it was: the
    /// same kind of carrier (cad-topo's verify step: `false` is
    /// Changed).
    pub fn same_kind_of_geometry(&self, shape: &NamedShape, index: u32) -> bool {
        signature(shape, self.kind, index).is_some_and(|s| {
            std::mem::discriminant(&s.carrier) == std::mem::discriminant(&self.signature.carrier)
        })
    }
}
