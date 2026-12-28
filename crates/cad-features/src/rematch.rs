//! Finding a face, edge or vertex of an imported body again on the file
//! read anew (Update from File): the app's kernel's rematch.py, its
//! rules ported over the bridge's measures (`cad_occt::rematch`).
//!
//! An imported body has no history: a file exported again after a change
//! may list every element differently. So a later feature's reference to
//! one is found again by what it was, never by its number: its measures
//! on the body as it was ([`Sig`]), compared with the new body's elements:
//!
//! 1. *the same*: the only element of its kind whose type fits (the same,
//!    or a general form an exporter may write instead) and whose every
//!    measure is as it was within tolerance (area, centre, its points on
//!    it facing as they did; ends, length, points); for a B-spline,
//!    *close*: the same within a thousandth of its size;
//! 2. *trimmed*: else the one element on the same surface or curve still
//!    covering one of its points, the surface or curve carrying as many as
//!    it did, none of the others holding a point of its rim: a face that
//!    grew or shrank as a neighbour moved, not one cut apart anew.
//!
//! Anything else is no match, with the reason, in the app's words: a
//! match is never a guess, and two that fit alike are none, as is an
//! element too small to tell from its neighbours.

use cad_occt::rematch::{ElementMeasure, Elements};
use cad_occt::{Kind, Shape};
use cad_words::features::rematch as words;
use std::sync::{Mutex, OnceLock};

/// What a body is, to know it again by its shape: volume, area,
/// centre, box, element counts.
#[derive(Clone, Debug, PartialEq)]
pub struct BodySig {
    pub volume: f64,
    pub area: f64,
    pub centre: [f64; 3],
    pub bbox: [f64; 6],
    pub counts: [usize; 3],
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    if n > 0.0 { a.map(|x| x / n) } else { [0.0; 3] }
}

fn parallel(a: [f64; 3], b: [f64; 3], ang: f64) -> bool {
    let c = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    dot(c, c).sqrt() <= ang
}

fn size_of(b: &[f64; 6]) -> f64 {
    dist([b[0], b[1], b[2]], [b[3], b[4], b[5]])
}

fn box_equal(a: &[f64; 6], b: &[f64; 6], lin: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= lin)
}

fn close(a: f64, b: f64, rel: f64, lin: f64) -> bool {
    (a - b).abs() <= (rel * a.abs().max(b.abs())).max(lin)
}

fn xyz(v: &[f64], i: usize) -> [f64; 3] {
    [v[3 * i], v[3 * i + 1], v[3 * i + 2]]
}

fn points(v: &[f64]) -> Vec<[f64; 3]> {
    (0..v.len() / 3).map(|i| xyz(v, i)).collect()
}

/// (length in mm, angle as a sine) within which two measures are one: a
/// tenth of a micron on a part a metre across or less, scaling with larger
/// ones.
pub fn tolerance(bbox: &[f64; 6]) -> (f64, f64) {
    let size = size_of(bbox);
    let lin = (1e-7 * size).max(1e-4);
    (lin, (lin / size.max(1.0)).max(1e-7))
}

impl BodySig {
    pub fn of(shape: &Shape) -> BodySig {
        let m = shape.mass_properties().unwrap_or_default();
        BodySig {
            volume: m.volume,
            area: m.area,
            centre: m.centre,
            bbox: [
                m.low[0], m.low[1], m.low[2], m.high[0], m.high[1], m.high[2],
            ],
            counts: [
                shape.count(Kind::Face) as usize,
                shape.count(Kind::Edge) as usize,
                shape.count(Kind::Vertex) as usize,
            ],
        }
    }

    /// Plainly the same body (rematch.py's `_quick`, `imports._pair`): as
    /// many faces, edges and vertices, in the same box.
    pub fn plainly(&self, other: &BodySig) -> bool {
        let (lin, _) = tolerance(&self.bbox);
        self.counts == other.counts && box_equal(&self.bbox, &other.bbox, lin * 10.0)
    }

    /// Of one shape (`same_body`): counts equal, measures within a
    /// millionth.
    pub fn same(&self, other: &BodySig) -> bool {
        let (lin, _) = tolerance(&self.bbox);
        self.counts == other.counts
            && close(self.volume, other.volume, 1e-6, lin * lin)
            && close(self.area, other.area, 1e-6, lin * lin)
            && dist(self.centre, other.centre) <= lin * 10.0
            && box_equal(&self.bbox, &other.bbox, lin * 10.0)
    }
}

/// OCCT's surface types that can be any surface, and curve types that can
/// be any curve: an exporter may write a torus as a surface of revolution
/// or a circle as a B-spline.
fn general(kind: Kind, code: u8) -> bool {
    match kind {
        // Bezier, B-spline, revolution, extrusion, offset, other
        Kind::Face => code >= 5,
        // Bezier, B-spline, offset, other
        Kind::Edge => code >= 5,
        Kind::Vertex => false,
    }
}

/// Whose place is a few numbers (rematch.py's `_ANALYTIC`, and the
/// B-splines' and Beziers' poles): compared by `same_carrier`; the rest by
/// points on them.
fn by_numbers(kind: Kind, code: u8) -> bool {
    match kind {
        Kind::Face => code <= 6,
        Kind::Edge => code <= 2 || code == 5 || code == 6,
        Kind::Vertex => false,
    }
}

fn types_fit(kind: Kind, a: u8, b: u8) -> bool {
    a == b || general(kind, a) || general(kind, b)
}

/// Whether two carriers of one type are one surface or curve: directions
/// either way, positions within `lin` (`_same_carrier`).
fn same_carrier(kind: Kind, code: u8, a: &[f64], b: &[f64], lin: f64, ang: f64) -> bool {
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let d = |v: &[f64], i: usize| unit(xyz(v, i));
    let p = |v: &[f64], i: usize| xyz(v, i);
    let rest = |from: usize| {
        a[from..]
            .iter()
            .zip(&b[from..])
            .all(|(x, y)| (x - y).abs() <= lin)
    };
    match (kind, code) {
        // plane
        (Kind::Face, 0) => parallel(d(a, 0), d(b, 0), ang) && dist(p(a, 1), p(b, 1)) <= lin,
        // cylinder, line
        (Kind::Face, 1) | (Kind::Edge, 0) => {
            parallel(d(a, 0), d(b, 0), ang) && dist(p(a, 1), p(b, 1)) <= lin && rest(6)
        }
        // cone
        (Kind::Face, 2) => {
            parallel(d(a, 0), d(b, 0), ang)
                && dist(p(a, 1), p(b, 1)) <= lin
                && (a[6] - b[6]).abs() <= ang
        }
        // sphere
        (Kind::Face, 3) => dist(p(a, 0), p(b, 0)) <= lin && (a[3] - b[3]).abs() <= lin,
        // torus, circle
        (Kind::Face, 4) | (Kind::Edge, 1) => {
            parallel(d(a, 0), d(b, 0), ang) && dist(p(a, 1), p(b, 1)) <= lin && rest(6)
        }
        // ellipse
        (Kind::Edge, 2) => {
            parallel(d(a, 0), d(b, 0), ang)
                && dist(p(a, 1), p(b, 1)) <= lin
                && parallel(d(a, 2), d(b, 2), ang)
                && rest(9)
        }
        // B-spline and Bezier surfaces: degrees and counts, then poles
        (Kind::Face, 5 | 6) => a[..4] == b[..4] && rest(4),
        (Kind::Edge, 5 | 6) => a[..2] == b[..2] && rest(2),
        _ => false,
    }
}

/// A reference's element as it was: its kind and measures, and how many
/// elements of its body lay on its surface or curve (`k`).
#[derive(Clone, Debug)]
pub struct Sig {
    pub kind: Kind,
    pub m: ElementMeasure,
    pub k: usize,
}

/// One body's elements, measured when first asked.
pub struct BodyIndex {
    pub name: String,
    pub elements: Elements,
    pub sig: BodySig,
    measures: [Vec<OnceLock<Option<ElementMeasure>>>; 3],
    /// Each element's peers on the same surface or curve, by index.
    same_on: Mutex<std::collections::HashMap<(u8, u32), usize>>,
}

impl std::fmt::Debug for BodyIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BodyIndex({}, {:?})", self.name, self.elements)
    }
}

fn slot(kind: Kind) -> usize {
    kind as usize
}

impl BodyIndex {
    pub fn new(name: &str, shape: &Shape) -> BodyIndex {
        let elements = Elements::of(shape);
        let n = |k: Kind| (0..elements.count(k)).map(|_| OnceLock::new()).collect();
        BodyIndex {
            name: name.to_owned(),
            sig: BodySig::of(shape),
            measures: [n(Kind::Vertex), n(Kind::Edge), n(Kind::Face)],
            elements,
            same_on: Mutex::new(Default::default()),
        }
    }

    pub fn count(&self, kind: Kind) -> u32 {
        self.measures[slot(kind)].len() as u32
    }

    /// Element `index` (1-based) measured.
    pub fn measure(&self, kind: Kind, index: u32) -> Option<&ElementMeasure> {
        self.measures[slot(kind)]
            .get((index as usize).checked_sub(1)?)?
            .get_or_init(|| self.elements.measure(kind, index).ok())
            .as_ref()
    }

    fn tol(&self) -> (f64, f64) {
        tolerance(&self.sig.bbox)
    }

    fn touches(&self, kind: Kind, index: u32, p: [f64; 3], lin: f64) -> bool {
        self.elements
            .distance(kind, index, p)
            .is_ok_and(|d| d <= lin)
    }

    fn facing(&self, index: u32, p: [f64; 3], normal: [f64; 3]) -> bool {
        self.elements
            .normal_at(index, p)
            .is_some_and(|n| dot(unit(n), normal) > 0.99)
    }

    /// Whether element `index` lies on the same surface (curve) as `m`,
    /// whose own points are `on`.
    fn on_carrier_of(
        &self,
        kind: Kind,
        index: u32,
        m: &ElementMeasure,
        on: &[[f64; 3]],
        lin: f64,
        ang: f64,
    ) -> bool {
        let Some(other) = self.measure(kind, index) else {
            return false;
        };
        if other.geometry != m.geometry {
            return false;
        }
        if by_numbers(kind, m.geometry) {
            return same_carrier(kind, m.geometry, &m.carrier, &other.carrier, lin, ang);
        }
        !on.is_empty()
            && on.iter().all(|p| {
                self.elements
                    .carrier_distance(kind, index, *p)
                    .is_ok_and(|d| d <= lin)
            })
    }

    /// How many elements of its kind lie on the surface (curve) element
    /// `index` lies on, it among them.
    fn count_on(&self, kind: Kind, index: u32) -> usize {
        if let Some(n) = self
            .same_on
            .lock()
            .ok()
            .and_then(|m| m.get(&(kind as u8, index)).copied())
        {
            return n;
        }
        let (lin, ang) = self.tol();
        let n = match self.measure(kind, index) {
            None => 1,
            Some(m) => {
                let on = points(&m.points);
                (1..=self.count(kind))
                    .filter(|&j| j == index || self.on_carrier_of(kind, j, m, &on, lin, ang))
                    .count()
            }
        };
        if let Ok(mut c) = self.same_on.lock() {
            c.insert((kind as u8, index), n);
        }
        n
    }

    /// What a reference to element `index` keeps (rematch.py's
    /// `reference`'s signature); none for an element that is not there or
    /// has no length.
    pub fn sig(&self, kind: Kind, index: u32) -> Option<Sig> {
        let m = self.measure(kind, index)?.clone();
        if kind == Kind::Edge && m.degenerated {
            return None;
        }
        let k = if kind == Kind::Vertex {
            1
        } else {
            self.count_on(kind, index)
        };
        Some(Sig { kind, m, k })
    }
}

/// How an element was found again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Same,
    Close,
    Trimmed,
}

/// Why a reference was not found again, in the app's words, and its
/// kind (`body`, `gone`, `ambiguous`, `split`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Miss {
    pub code: &'static str,
    pub reason: cad_words::Text,
}

fn miss(code: &'static str, reason: cad_words::Text) -> Miss {
    Miss { code, reason }
}

fn word(kind: Kind) -> cad_words::Msg {
    match kind {
        Kind::Face => words::FACE,
        Kind::Edge => words::EDGE,
        Kind::Vertex => words::VERTEX,
    }
}

fn words_of(kind: Kind) -> cad_words::Msg {
    match kind {
        Kind::Face => words::FACES,
        Kind::Edge => words::EDGES,
        Kind::Vertex => words::VERTICES,
    }
}

/// Whether an element is too small to tell apart by where it is: an edge
/// under ten tolerances long, a face under ten tolerances wide (its area
/// over its size). Real files have edges 0.00004 mm long beside their
/// neighbours; nobody picks one on purpose, and a match there would be a
/// guess.
fn too_small(s: &Sig, lin: f64) -> bool {
    match s.kind {
        Kind::Edge => s.m.size < 10.0 * lin,
        Kind::Face => {
            let size = size_of(&s.m.bbox);
            size <= 0.0 || s.m.size / size < 10.0 * lin
        }
        Kind::Vertex => false,
    }
}

/// Rule 1 for a face: the faces of `body` with every measure as it was.
/// Its box only sifts, within a thousandth of its size.
fn same_faces(body: &BodyIndex, s: &Sig, lin: f64) -> Vec<u32> {
    let loose = (10.0 * lin).max(1e-3 * size_of(&s.m.bbox));
    let pts = points(&s.m.points);
    let normals = points(&s.m.normals);
    (1..=body.count(Kind::Face))
        .filter(|&i| {
            let Some(m) = body.measure(Kind::Face, i) else {
                return false;
            };
            types_fit(Kind::Face, m.geometry, s.m.geometry)
                && box_equal(&m.bbox, &s.m.bbox, loose)
                && close(m.size, s.m.size, 1e-5, lin * lin)
                && dist(m.centre, s.m.centre) <= lin
                && pts
                    .iter()
                    .zip(&normals)
                    .all(|(p, n)| body.touches(Kind::Face, i, *p, lin) && body.facing(i, *p, *n))
        })
        .collect()
}

/// Rule 1 loosened for a general surface (a B-spline): within a
/// thousandth of its area and size, facing as it did.
fn close_faces(body: &BodyIndex, s: &Sig, lin: f64) -> Vec<u32> {
    if !general(Kind::Face, s.m.geometry) || s.m.points.is_empty() {
        return vec![];
    }
    let near = lin.max(1e-3 * size_of(&s.m.bbox));
    let pts = points(&s.m.points);
    let normals = points(&s.m.normals);
    (1..=body.count(Kind::Face))
        .filter(|&i| {
            let Some(m) = body.measure(Kind::Face, i) else {
                return false;
            };
            general(Kind::Face, m.geometry)
                && box_equal(&m.bbox, &s.m.bbox, near)
                && close(m.size, s.m.size, 1e-3, near * near)
                && dist(m.centre, s.m.centre) <= near
                && pts
                    .iter()
                    .zip(&normals)
                    .all(|(p, n)| body.touches(Kind::Face, i, *p, near) && body.facing(i, *p, *n))
        })
        .collect()
}

fn ends(m: &ElementMeasure) -> ([f64; 3], [f64; 3]) {
    if m.rim.len() >= 6 {
        (xyz(&m.rim, 0), xyz(&m.rim, 1))
    } else {
        ([0.0; 3], [0.0; 3])
    }
}

fn same_ends(m: &ElementMeasure, s: &ElementMeasure, lin: f64) -> bool {
    let (p, q) = ends(m);
    let (a, b) = ends(s);
    (dist(p, a) <= lin && dist(q, b) <= lin) || (dist(p, b) <= lin && dist(q, a) <= lin)
}

/// Rule 1 for an edge: the edges of `body` with every measure as it was.
fn same_edges(body: &BodyIndex, s: &Sig, lin: f64) -> Vec<u32> {
    let pts = points(&s.m.points);
    (1..=body.count(Kind::Edge))
        .filter(|&i| {
            let Some(m) = body.measure(Kind::Edge, i) else {
                return false;
            };
            !m.degenerated
                && types_fit(Kind::Edge, m.geometry, s.m.geometry)
                && same_ends(m, &s.m, lin)
                && close(m.size, s.m.size, 1e-6, lin)
                && pts.iter().all(|p| body.touches(Kind::Edge, i, *p, lin))
        })
        .collect()
}

/// Rule 1 loosened for a general curve: its ends exact, its length and
/// points within a thousandth of its length.
fn close_edges(body: &BodyIndex, s: &Sig, lin: f64) -> Vec<u32> {
    if !general(Kind::Edge, s.m.geometry) {
        return vec![];
    }
    let near = lin.max(1e-3 * s.m.size);
    let pts = points(&s.m.points);
    (1..=body.count(Kind::Edge))
        .filter(|&i| {
            let Some(m) = body.measure(Kind::Edge, i) else {
                return false;
            };
            !m.degenerated
                && general(Kind::Edge, m.geometry)
                && same_ends(m, &s.m, lin)
                && (m.size - s.m.size).abs() <= near
                && pts.iter().all(|p| body.touches(Kind::Edge, i, *p, near))
        })
        .collect()
}

/// Rule 2: the one element on the same surface (curve) still covering one
/// of the stored points, the surface (curve) carrying as many as it did.
fn trimmed(body: &BodyIndex, s: &Sig, lin: f64, ang: f64) -> Result<u32, Miss> {
    let kind = s.kind;
    let what = word(kind);
    let pts = points(&s.m.points);
    if pts.is_empty() {
        return Err(miss(
            "gone",
            words::no_what_of_name_is_the(&body.name, what),
        ));
    }
    let on: Vec<u32> = (1..=body.count(kind))
        .filter(|&i| {
            body.measure(kind, i).is_some_and(|m| {
                m.geometry == s.m.geometry
                    && !(kind == Kind::Edge && m.degenerated)
                    && if by_numbers(kind, s.m.geometry) {
                        same_carrier(kind, s.m.geometry, &s.m.carrier, &m.carrier, lin, ang)
                    } else {
                        pts.iter().all(|p| {
                            body.elements
                                .carrier_distance(kind, i, *p)
                                .is_ok_and(|d| d <= lin)
                        })
                    }
            })
        })
        .collect();
    if on.is_empty() {
        return Err(miss(
            "gone",
            words::no_what_of_name_is_where(&body.name, what),
        ));
    }
    if on.len() != s.k {
        return Err(miss(
            "split",
            words::the_what_is_split_or_joined(&body.name, what),
        ));
    }
    let normals = points(&s.m.normals);
    let over: Vec<u32> = on
        .iter()
        .copied()
        .filter(|&i| {
            pts.iter().enumerate().any(|(j, p)| {
                body.touches(kind, i, *p, lin)
                    && (kind != Kind::Face || normals.get(j).is_none_or(|n| body.facing(i, *p, *n)))
            })
        })
        .collect();
    match over.as_slice() {
        [one] => {
            // where it reached must not now be inside another on its
            // surface (curve): then it is split anew, not trimmed
            let rim: Vec<[f64; 3]> = if kind == Kind::Face {
                points(&s.m.rim)
            } else {
                let (a, b) = ends(&s.m);
                vec![a, b]
            };
            let strictly = |i: u32, p: [f64; 3]| {
                body.touches(kind, i, p, lin)
                    && body
                        .elements
                        .boundary_distance(kind, i, p)
                        .is_ok_and(|d| d > lin)
            };
            if on
                .iter()
                .filter(|&&i| i != *one)
                .any(|&i| rim.iter().any(|p| strictly(i, *p)))
            {
                return Err(miss(
                    "split",
                    words::the_what_is_split_anew_in(&body.name, what),
                ));
            }
            Ok(*one)
        }
        [] => Err(miss(
            "gone",
            words::no_what_of_name_is_where(&body.name, what),
        )),
        many => Err(miss(
            "ambiguous",
            words::count_what_s_of_name_could(many.len(), &body.name, words_of(kind)),
        )),
    }
}

/// The element of `body` (the file read anew) that `s` was, by the rules
/// above, or why none is. `tol_of`: the body the reference was taken on
/// (its tolerance is the reference's).
pub fn find(s: &Sig, body: &BodyIndex, tol_of: &BodySig) -> Result<(u32, How), Miss> {
    let (lin, ang) = tolerance(&tol_of.bbox);
    if too_small(s, lin) {
        return Err(miss(
            "ambiguous",
            words::the_kind_is_too_small_to(word(s.kind)),
        ));
    }
    match s.kind {
        Kind::Face => {
            let same = same_faces(body, s, lin);
            match same.as_slice() {
                [one] => return Ok((*one, How::Same)),
                [] => {}
                many => {
                    return Err(miss(
                        "ambiguous",
                        words::count_faces_of_name_are_like(many.len(), &body.name),
                    ));
                }
            }
            let near = close_faces(body, s, lin);
            match near.as_slice() {
                [one] => return Ok((*one, How::Close)),
                [] => {}
                many => {
                    return Err(miss(
                        "ambiguous",
                        words::count_faces_of_name_are_like(many.len(), &body.name),
                    ));
                }
            }
            trimmed(body, s, lin, ang).map(|i| (i, How::Trimmed))
        }
        Kind::Edge => {
            let same = same_edges(body, s, lin);
            match same.as_slice() {
                [one] => return Ok((*one, How::Same)),
                [] => {}
                many => {
                    return Err(miss(
                        "ambiguous",
                        words::count_edges_of_name_are_like(many.len(), &body.name),
                    ));
                }
            }
            let near = close_edges(body, s, lin);
            match near.as_slice() {
                [one] => return Ok((*one, How::Close)),
                [] => {}
                many => {
                    return Err(miss(
                        "ambiguous",
                        words::count_edges_of_name_are_like(many.len(), &body.name),
                    ));
                }
            }
            trimmed(body, s, lin, ang).map(|i| (i, How::Trimmed))
        }
        Kind::Vertex => {
            let p = xyz(&s.m.points, 0);
            let at: Vec<u32> = (1..=body.count(Kind::Vertex))
                .filter(|&i| {
                    body.measure(Kind::Vertex, i)
                        .is_some_and(|m| dist(xyz(&m.points, 0), p) <= lin)
                })
                .collect();
            match at.as_slice() {
                [one] => Ok((*one, How::Same)),
                [] => Err(miss("gone", words::no_vertex_of_name_is_where(&body.name))),
                many => Err(miss(
                    "ambiguous",
                    words::count_vertices_of_name_are_like(many.len(), &body.name),
                )),
            }
        }
    }
}
