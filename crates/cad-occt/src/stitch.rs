//! The faces two meshers made for drawing, closed along the edges between
//! them. A face Velarium meshes takes, along each edge,
//! the points the face beside it was meshed with (BRepMesh's, or ones made
//! once where only Velarium's faces meet: `shared_spline_faces`), and puts
//! points of its own between two of them on the straight line between:
//! for its trim's sake, and where its grid's lines cross the trim. Each
//! such point lies on an edge of a triangle of the face beside it, which
//! is cut there into a fan: both faces then have every point along the
//! edge, the same to the bit, and the drawn mesh closes (welded by place,
//! every triangle's edge another's, once each way).
//!
//! Faces are matched by place alone, each point as its corners are drawn:
//! float32, minus zero as zero.

use crate::mesh::{FaceTriangles, SplineFace};
use std::collections::HashMap;

/// A place as drawn, to match corners by.
type Key = [u32; 3];

fn key(p: [f32; 3]) -> Key {
    p.map(|x| (x + 0.0).to_bits())
}

fn drawn(p: [f64; 3]) -> [f32; 3] {
    p.map(|x| x as f32)
}

fn wide(p: [f32; 3]) -> [f64; 3] {
    p.map(f64::from)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Two places further apart than both meshers' one place (BRepMesh's
/// `Precision::Confusion`, Velarium's `ONE_PLACE`): a triangle with two
/// corners nearer is left out by both.
fn apart(a: [f64; 3], b: [f64; 3]) -> bool {
    let d = sub(a, b);
    dot(d, d).sqrt() > 1e-7
}

/// How near a chord's end a point a face put on it, past that end as
/// worked and drawn, is taken as on the chord there: its place worked from
/// the face's own surface where the shared point is BRepMesh's node, the
/// two the vertex's tolerance apart (a torus's grid line through a fillet's
/// corner put its crossing 1.6e-7 from it, just past it),
/// and a few float32 steps where it is (one is 1.9e-6 at 20 mm).
fn near_end(p: [f32; 3], end: [f64; 3]) -> bool {
    let d = sub(wide(p), end);
    let size = end.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    dot(d, d).sqrt() <= 1e-6 + 4.0 * f64::from(f32::EPSILON) * size
}

/// `v` made a unit vector; `or` where it has no length.
fn unit(v: [f64; 3], or: [f32; 3]) -> [f32; 3] {
    let length = dot(v, v).sqrt();
    if length > 1e-12 {
        v.map(|x| (x / length) as f32)
    } else {
        or
    }
}

/// `a` and `b` mixed `s` of the way to `b`, made a unit vector again: a
/// normal at a point on the line between two corners, as the triangle's
/// shading has it there (`a` where they cancel).
fn mix(a: [f32; 3], b: [f32; 3], s: f64) -> [f32; 3] {
    unit(
        std::array::from_fn(|k| a[k] as f64 * (1.0 - s) + b[k] as f64 * s),
        a,
    )
}

/// A straight piece of an edge between two of its shared points (`from`
/// and `to`, as drawn, the lesser key first) and every point a face put
/// on it, by how far along: each face beside it must have them all.
struct Chord {
    from: [f64; 3],
    to: [f64; 3],
    /// Its ends as the faces' loops have them, before they are drawn.
    ends: [[f64; 3]; 2],
    /// How far along, as drawn, as worked.
    points: Vec<(f64, [f32; 3], [f64; 3])>,
}

impl Chord {
    fn along(&self, p: [f64; 3]) -> f64 {
        let d = sub(self.to, self.from);
        dot(sub(p, self.from), d) / dot(d, d)
    }

    /// Where the points strictly between `fa` and `fb` (how far along) are.
    fn span(&self, fa: f64, fb: f64) -> std::ops::Range<usize> {
        let (lo, hi) = if fa < fb { (fa, fb) } else { (fb, fa) };
        let first = self.points.partition_point(|p| p.0 <= lo);
        let last = self.points.partition_point(|p| p.0 < hi);
        first..last.max(first)
    }

    /// The points strictly between `fa` and `fb`, in order from `fa`.
    fn between(&self, fa: f64, fb: f64) -> Vec<(f64, [f32; 3])> {
        let mut run: Vec<(f64, [f32; 3])> = self.points[self.span(fa, fb)]
            .iter()
            .map(|p| (p.0, p.1))
            .collect();
        if fa > fb {
            run.reverse();
        }
        run
    }
}

/// Every chord a face put points on, in its keys' order, and each place
/// on one (its ends and its points): the chords it is on, how far along.
/// `one` holds each point one face put on a chord as near another's as
/// Velarium's two corners on one place, and the one kept for both: two
/// faces' points for their trims 1.6e-8 apart (a fillet's
/// torus beside its B-spline round) were one place to the chord, and the
/// face whose point went kept a corner the other had not.
struct Chords {
    chords: Vec<Chord>,
    at: HashMap<Key, Vec<(usize, f64)>>,
    one: HashMap<Key, [f32; 3]>,
}

fn chords_of(meshed: &[(&SplineFace, &FaceTriangles)]) -> Chords {
    let mut by: HashMap<(Key, Key), Chord> = HashMap::new();
    for (face, mesh) in meshed {
        for (r, (ring, shared)) in face.points.iter().zip(&face.shared).enumerate() {
            let n = ring.len();
            let starts: Vec<usize> = (0..n).filter(|&k| shared.get(k) == Some(&true)).collect();
            if n < 2 || shared.len() != n || starts.is_empty() {
                continue;
            }
            // each point's chord, and the chord of the segment after it:
            // from the shared point at or before it to the next
            let mut chord_of = vec![0usize; n];
            for (j, &s) in starts.iter().enumerate() {
                let end = starts[(j + 1) % starts.len()];
                let mut k = s;
                loop {
                    chord_of[k] = j;
                    k = (k + 1) % n;
                    if k == end {
                        break;
                    }
                }
            }
            let mut add = |j: usize, p: [f64; 3]| {
                let (wa, wb) = (ring[starts[j]], ring[starts[(j + 1) % starts.len()]]);
                let (a, b) = (drawn(wa), drawn(wb));
                let (ka, kb) = (key(a), key(b));
                if ka == kb {
                    return;
                }
                let (from, to, ends, k) = if ka < kb {
                    (a, b, [wa, wb], (ka, kb))
                } else {
                    (b, a, [wb, wa], (kb, ka))
                };
                let chord = by.entry(k).or_insert_with(|| Chord {
                    from: wide(from),
                    to: wide(to),
                    ends,
                    points: vec![],
                });
                let f = chord.along(p);
                chord.points.push((f, drawn(p), p));
            };
            // the face's own points between shared ones, for its trim
            for k in 0..n {
                if !shared[k] {
                    add(chord_of[k], ring[k]);
                }
            }
            // and its mesher's, where its lines cross the trim: on the
            // segment from whichever of its two points comes first
            for t in mesh.trim.iter().filter(|t| t.ring as usize == r) {
                let (a, b) = (t.a as usize, t.b as usize);
                if a >= n || b >= n {
                    continue;
                }
                let k = if (b + n - a) % n <= n / 2 { a } else { b };
                add(chord_of[k], t.point);
            }
        }
    }
    let mut keys: Vec<(Key, Key)> = by.keys().copied().collect();
    keys.sort_unstable();
    let ends: std::collections::HashSet<Key> = keys.iter().flat_map(|k| [k.0, k.1]).collect();
    let mut out = Chords {
        chords: Vec::with_capacity(keys.len()),
        at: HashMap::new(),
        one: HashMap::new(),
    };
    for k in keys {
        let mut chord = by.remove(&k).expect("a key of the map");
        // none on one place with an end or another (as near as both
        // meshers' two corners on one place: they leave out such a sliver)
        let (from, to) = (chord.from, chord.to);
        // one just past an end, as rounding puts it, on the chord at that
        // end: every face beside it is cut there too
        for p in &mut chord.points {
            if p.0 <= 0.0 && near_end(p.1, from) {
                p.0 = f64::MIN_POSITIVE;
            } else if p.0 >= 1.0 && near_end(p.1, to) {
                p.0 = 1.0 - f64::EPSILON;
            }
        }
        // as near an end as Velarium's two corners on one place, judged as
        // it judges them, before they are drawn: it leaves out the sliver
        // between (one 1.03e-7 from its end, 9.6e-8 drawn, was kept by it
        // and left out here, and the face beside had no corner there)
        // and none drawn on an end's place
        let [e0, e1] = chord.ends;
        let (k0, k1) = (key(drawn(from)), key(drawn(to)));
        chord.points.retain(|p| {
            p.0 > 0.0
                && p.0 < 1.0
                && apart(p.2, e0)
                && apart(p.2, e1)
                && key(p.1) != k0
                && key(p.1) != k1
        });
        chord
            .points
            .sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| key(a.1).cmp(&key(b.1))));
        // two faces' points on one place, judged as Velarium judges it, one:
        // the other's corners moved onto it (`Chords::one`); a shared point
        // never, for the chords it ends are found by it
        chord.points.dedup_by(|a, b| {
            let one = !apart(a.2, b.2);
            if one && key(a.1) != key(b.1) && !ends.contains(&key(a.1)) {
                out.one.insert(key(a.1), b.1);
            }
            one
        });
        if chord.points.is_empty() {
            continue;
        }
        let id = out.chords.len();
        out.at.entry(k.0).or_default().push((id, 0.0));
        out.at.entry(k.1).or_default().push((id, 1.0));
        for p in &chord.points {
            out.at.entry(key(p.1)).or_default().push((id, p.0));
        }
        out.chords.push(chord);
    }
    out
}

/// `faces` (a shape's every face, in order, three corners a triangle)
/// with the triangles of the faces the mesher meshed (`meshed`) and of
/// those beside them cut where a chord has points between two of a
/// triangle's corners: each face that changed, by its index, anew.
pub(crate) fn stitch(
    faces: &[(&[f32], &[f32])],
    meshed: &[(&SplineFace, &FaceTriangles)],
) -> Vec<(usize, Vec<f32>, Vec<f32>)> {
    let chords = chords_of(meshed);
    if chords.chords.is_empty() && chords.one.is_empty() {
        return vec![];
    }
    let mut scan: Vec<usize> = meshed
        .iter()
        .flat_map(|(f, _)| std::iter::once(f.face).chain(f.neighbours.iter().copied()))
        .map(|k| k as usize)
        .filter(|&k| k < faces.len())
        .collect();
    scan.sort_unstable();
    scan.dedup();
    scan.into_iter()
        .filter_map(|k| {
            let (positions, normals) = faces[k];
            cut(positions, normals, &chords).map(|(p, n)| (k, p, n))
        })
        .collect()
}

/// A face's triangles (three corners each) with each one cut where a
/// chord has points between two of its corners: a fan from the corner
/// across where one edge is cut, from the middle where more are; none
/// where nothing is cut.
fn cut(positions: &[f32], normals: &[f32], chords: &Chords) -> Option<(Vec<f32>, Vec<f32>)> {
    // each corner as drawn, or the point kept for it where a chord took
    // another for it (`Chords::one`)
    let raw = |c: usize| [positions[3 * c], positions[3 * c + 1], positions[3 * c + 2]];
    let corner = |c: usize| {
        let p = raw(c);
        chords.one.get(&key(p)).copied().unwrap_or(p)
    };
    let normal = |c: usize| [normals[3 * c], normals[3 * c + 1], normals[3 * c + 2]];
    // the chord two corners are on and how far along, where it has points
    // between them
    let on = |a: usize, b: usize| -> Option<(usize, f64, f64)> {
        let (ma, mb) = (
            chords.at.get(&key(corner(a)))?,
            chords.at.get(&key(corner(b)))?,
        );
        ma.iter().find_map(|&(ca, fa)| {
            mb.iter().find_map(|&(cb, fb)| {
                (ca == cb && !chords.chords[ca].span(fa, fb).is_empty()).then_some((ca, fa, fb))
            })
        })
    };
    // the points on the edge from corner `a` to `b`, with their normals
    let points = |a: usize, b: usize, (id, fa, fb): (usize, f64, f64)| {
        let (na, nb) = (normal(a), normal(b));
        chords.chords[id]
            .between(fa, fb)
            .into_iter()
            .map(move |(f, q)| (q, mix(na, nb, (f - fa) / (fb - fa))))
    };
    let mut out: Option<(Vec<f32>, Vec<f32>)> = None;
    for t in 0..positions.len() / 9 {
        let c = [3 * t, 3 * t + 1, 3 * t + 2];
        let cuts: [Option<(usize, f64, f64)>; 3] =
            std::array::from_fn(|i| on(c[i], c[(i + 1) % 3]));
        let count = cuts.iter().filter(|x| x.is_some()).count();
        let moved = c.iter().any(|&k| corner(k) != raw(k));
        if count == 0 && !moved {
            if let Some((p, n)) = out.as_mut() {
                p.extend_from_slice(&positions[9 * t..9 * t + 9]);
                n.extend_from_slice(&normals[9 * t..9 * t + 9]);
            }
            continue;
        }
        if count == 0 {
            // a corner moved onto the point kept for it, nothing cut; the
            // sliver between the two left out, as both meshers leave out a
            // triangle with two corners on one place
            let (p, n) =
                out.get_or_insert_with(|| (positions[..9 * t].to_vec(), normals[..9 * t].to_vec()));
            let q = c.map(|k| key(corner(k)));
            if q[0] != q[1] && q[1] != q[2] && q[2] != q[0] {
                for &k in &c {
                    p.extend_from_slice(&corner(k));
                    n.extend_from_slice(&normals[3 * k..3 * k + 3]);
                }
            }
            continue;
        }
        let (p, n) =
            out.get_or_insert_with(|| (positions[..9 * t].to_vec(), normals[..9 * t].to_vec()));
        // each corner's normal on the side the triangle is wound to, judged
        // by its float32 corners, as both meshers turn them (a sliver cut
        // can wind a piece the other way in floats)
        let mut put = |tri: [([f32; 3], [f32; 3]); 3]| {
            // none with two corners on one place as drawn
            let q = tri.map(|(q, _)| key(q));
            if q[0] == q[1] || q[1] == q[2] || q[2] == q[0] {
                return;
            }
            let [a, b, c] = tri.map(|(q, _)| wide(q));
            let x = sub(b, a);
            let y = sub(c, a);
            let flat = [
                x[1] * y[2] - x[2] * y[1],
                x[2] * y[0] - x[0] * y[2],
                x[0] * y[1] - x[1] * y[0],
            ];
            for (q, m) in tri {
                p.extend_from_slice(&q);
                if dot(wide(m), flat) < 0.0 {
                    n.extend_from_slice(&m.map(|v| -v));
                } else {
                    n.extend_from_slice(&m);
                }
            }
        };
        let at = |k: usize| (corner(k), normal(k));
        if count == 1 {
            // the edge cut, its points in order, and the corner across
            let i = cuts.iter().position(Option::is_some).expect("one edge cut");
            let (a, b, apex) = (c[i], c[(i + 1) % 3], c[(i + 2) % 3]);
            let mut run = vec![at(a)];
            run.extend(points(a, b, cuts[i].expect("this edge is cut")));
            run.push(at(b));
            for w in run.windows(2) {
                put([w[0], w[1], at(apex)]);
            }
        } else {
            // round the outline, the points put in, from the middle
            let mut ring = Vec::new();
            for i in 0..3 {
                let (a, b) = (c[i], c[(i + 1) % 3]);
                ring.push(at(a));
                if let Some(x) = cuts[i] {
                    ring.extend(points(a, b, x));
                }
            }
            let corners = c.map(|k| wide(corner(k)));
            let middle: [f64; 3] =
                std::array::from_fn(|k| (corners[0][k] + corners[1][k] + corners[2][k]) / 3.0);
            let facing = c.map(|k| wide(normal(k)));
            let sum: [f64; 3] = std::array::from_fn(|k| facing[0][k] + facing[1][k] + facing[2][k]);
            let m = (drawn(middle), unit(sum, normal(c[0])));
            for k in 0..ring.len() {
                put([ring[k], ring[(k + 1) % ring.len()], m]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::TrimPoint;

    /// Three corners a triangle, each normal up.
    fn face(triangles: &[[[f32; 3]; 3]]) -> (Vec<f32>, Vec<f32>) {
        let p = triangles.iter().flatten().flatten().copied().collect();
        let n = triangles
            .iter()
            .flat_map(|_| [0.0f32, 0.0, 1.0].repeat(3))
            .collect();
        (p, n)
    }

    /// Each triangle's edges, as directed pairs of places.
    fn edges(positions: &[f32]) -> Vec<(Key, Key)> {
        positions
            .chunks_exact(9)
            .flat_map(|t| {
                let c = [0, 1, 2].map(|i| key([t[3 * i], t[3 * i + 1], t[3 * i + 2]]));
                [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])]
            })
            .collect()
    }

    fn area(positions: &[f32]) -> f64 {
        positions
            .chunks_exact(9)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|i| wide([t[3 * i], t[3 * i + 1], t[3 * i + 2]]));
                let (u, v) = (sub(b, a), sub(c, a));
                let x = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                0.5 * dot(x, x).sqrt()
            })
            .sum()
    }

    /// A unit square above the x axis meshed by the mesher, its bottom
    /// edge's shared points its corners, with a point of its own at
    /// x = 0.25 (for its trim) and one where a grid line crossed at 0.5.
    fn square() -> (SplineFace, FaceTriangles) {
        let spline = SplineFace {
            face: 0,
            points: vec![vec![
                [0.0, 0.0, 0.0],
                [0.25, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ]],
            shared: vec![vec![true, false, true, true, true]],
            neighbours: vec![1],
            ..SplineFace::default()
        };
        let (positions, normals) = face(&[
            [[0.0, 0.0, 0.0], [0.25, 0.0, 0.0], [0.0, 1.0, 0.0]],
            [[0.25, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 1.0, 0.0]],
            [[0.5, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
            [[0.5, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
        ]);
        let mesh = FaceTriangles {
            positions,
            normals,
            trim: vec![TrimPoint {
                ring: 0,
                a: 1,
                b: 2,
                point: [0.5, 0.0, 0.0],
            }],
        };
        (spline, mesh)
    }

    #[test]
    fn the_face_beside_takes_every_point_put_on_their_edge() {
        let (spline, mesh) = square();
        // below the x axis, one triangle on the edge, as BRepMesh left it
        let (below, below_n) = face(&[[[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.5, -1.0, 0.0]]]);
        let faces = [
            (&mesh.positions[..], &mesh.normals[..]),
            (&below[..], &below_n[..]),
        ];
        let changed = stitch(&faces, &[(&spline, &mesh)]);
        assert_eq!(changed.len(), 1, "the square has its points already");
        let (k, p, n) = &changed[0];
        assert_eq!(*k, 1);
        assert_eq!(p.len() / 9, 3, "a fan of three: {p:?}");
        assert!((area(p) - area(&below)).abs() < 1e-6);
        assert!(n.chunks_exact(3).all(|v| (v[2] - 1.0).abs() < 1e-6));
        // every edge along the axis one face's one way, the other's the
        // other way: the two close
        let on_axis = |e: &(Key, Key)| e.0[1] == 0f32.to_bits() && e.1[1] == 0f32.to_bits();
        let mut theirs: Vec<(Key, Key)> = edges(p)
            .into_iter()
            .filter(on_axis)
            .map(|(a, b)| (b, a))
            .collect();
        let mut ours: Vec<(Key, Key)> =
            edges(&mesh.positions).into_iter().filter(on_axis).collect();
        theirs.sort_unstable();
        ours.sort_unstable();
        assert_eq!(theirs, ours);
    }

    #[test]
    fn a_triangle_cut_on_two_edges_is_a_fan_from_its_middle() {
        let (spline, mesh) = square();
        // the same square's left side has a point too, and one triangle
        // has both edges on them
        let mut spline = spline;
        spline.points[0].push([0.0, 0.5, 0.0]);
        spline.shared[0].push(false);
        let (corner, corner_n) = face(&[[[0.0, 1.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]]);
        let faces = [
            (&mesh.positions[..], &mesh.normals[..]),
            (&corner[..], &corner_n[..]),
        ];
        let changed = stitch(&faces, &[(&spline, &mesh)]);
        let (_, p, n) = changed.iter().find(|c| c.0 == 1).expect("the corner cut");
        // the outline's six points round the middle
        assert_eq!(p.len() / 9, 6);
        assert!((area(p) - area(&corner)).abs() < 1e-6);
        assert!(n.chunks_exact(3).all(|v| (v[2] - 1.0).abs() < 1e-6));
    }

    #[test]
    fn faces_with_no_point_between_their_corners_stay_as_they_are() {
        let (spline, mesh) = square();
        let (far, far_n) = face(&[[[5.0, 0.0, 0.0], [6.0, 0.0, 0.0], [5.5, 1.0, 0.0]]]);
        let faces = [
            (&mesh.positions[..], &mesh.normals[..]),
            (&far[..], &far_n[..]),
        ];
        assert!(stitch(&faces, &[(&spline, &mesh)]).is_empty());
    }
}
