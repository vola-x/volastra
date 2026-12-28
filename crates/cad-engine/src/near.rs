//! Which bodies are worth comparing exactly (`interference.rs`).
//!
//! Two bodies' boxes meet far more often than the bodies do: the box of a
//! hull's plating holds everything in the ship, and each of those pairs went
//! to OCCT's common of the whole hull and a bolt. So each body is meshed
//! once, its triangles kept in a tree of boxes, and a pair is compared
//! exactly only where the two come within what their meshes may be out by,
//! or one may be inside the other. That is only ever a reason to leave a pair
//! out: whatever a mesh cannot say is compared as before.

use cad_features::box_of_shape;
use cad_occt::{Cancel, Matrix, Shape};
use cad_topo::NamedShape;
use glam::{DAffine3, DMat3, DVec3};
use std::sync::Arc;

/// What a mesh is made within, mm: a body's diagonal over this many, no finer
/// than the first and no coarser than the second.
const PER_SIZE: f64 = 20_000.0;
const FINEST: f64 = 0.05;
const COARSEST: f64 = 1.0;
/// Triangles in a leaf.
const LEAF: usize = 4;
/// Pairs of triangles measured before a pair of bodies is left to OCCT: two
/// large faces side by side just out of reach.
const MOST: usize = 2_000_000;

struct Node {
    low: DVec3,
    high: DVec3,
    /// A leaf's first triangle, else the first of its two nodes, side by side.
    first: u32,
    /// How many triangles; none: not a leaf.
    count: u32,
}

/// A body's surface as triangles, in its own place.
pub(crate) struct Skin {
    triangles: Vec<[DVec3; 3]>,
    nodes: Vec<Node>,
    /// How far the triangles may be from the body, mm.
    out_by: f64,
    /// One solid, whose inside a ray tells.
    one: bool,
}

/// What two bodies' meshes say of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Says {
    /// They share nothing and are further apart than was asked.
    Apart,
    /// They may meet: only comparing them says.
    Perhaps,
}

impl Skin {
    fn of(positions: &[f32], out_by: f64, one: bool) -> Skin {
        let at = |c: &[f32]| DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64);
        let mut triangles: Vec<[DVec3; 3]> = positions
            .chunks_exact(9)
            .map(|t| [at(&t[0..3]), at(&t[3..6]), at(&t[6..9])])
            .collect();
        let mut nodes = vec![];
        if !triangles.is_empty() {
            nodes.push(Node {
                low: DVec3::ZERO,
                high: DVec3::ZERO,
                first: 0,
                count: triangles.len() as u32,
            });
            let mut todo = vec![0];
            while let Some(n) = todo.pop() {
                let (first, count) = (nodes[n].first as usize, nodes[n].count as usize);
                let its = &mut triangles[first..first + count];
                let (mut low, mut high) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
                for p in its.iter().flatten() {
                    low = low.min(*p);
                    high = high.max(*p);
                }
                (nodes[n].low, nodes[n].high) = (low, high);
                if count <= LEAF {
                    continue;
                }
                let size = high - low;
                let axis = (0..3)
                    .max_by(|a, b| size[*a].total_cmp(&size[*b]))
                    .unwrap_or(0);
                let half = count / 2;
                let middle = |t: &[DVec3; 3]| t[0][axis] + t[1][axis] + t[2][axis];
                its.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
                let next = nodes.len();
                for (first, count) in [(first, half), (first + half, count - half)] {
                    nodes.push(Node {
                        low: DVec3::ZERO,
                        high: DVec3::ZERO,
                        first: first as u32,
                        count: count as u32,
                    });
                }
                (nodes[n].first, nodes[n].count) = (next as u32, 0);
                todo.extend([next, next + 1]);
            }
        }
        Skin {
            triangles,
            nodes,
            out_by,
            one,
        }
    }

    /// Whether `p` is inside, by the triangles a line from it crosses; none
    /// where three lines do not agree (one along an edge meets it twice).
    fn holds(&self, p: DVec3) -> Option<bool> {
        // no direction a model's own faces and edges are likely to have
        let ways = [
            DVec3::new(0.577_31, 0.211_71, 0.788_63),
            DVec3::new(-0.318_9, 0.901_7, 0.291_3),
            DVec3::new(0.128_3, -0.473_9, -0.871_1),
        ];
        let odd = ways.map(|way| self.crossed(p, way) % 2 == 1);
        (odd[0] == odd[1] && odd[1] == odd[2]).then_some(odd[0])
    }

    /// How many triangles the half line from `p` along `way` crosses.
    fn crossed(&self, p: DVec3, way: DVec3) -> usize {
        let over = way.recip();
        let mut todo = vec![0usize];
        let mut n = 0;
        while let Some(i) = todo.pop() {
            let Some(node) = self.nodes.get(i) else {
                continue;
            };
            let (a, b) = ((node.low - p) * over, (node.high - p) * over);
            let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
            if far < 0.0 || near > far {
                continue;
            }
            if node.count == 0 {
                todo.extend([node.first as usize, node.first as usize + 1]);
                continue;
            }
            let first = node.first as usize;
            n += self.triangles[first..first + node.count as usize]
                .iter()
                .filter(|t| crosses(p, way, t).is_some_and(|s| s > 0.0))
                .count();
        }
        n
    }
}

/// Where along `p + s way` the line meets a triangle.
fn crosses(p: DVec3, way: DVec3, t: &[DVec3; 3]) -> Option<f64> {
    let (u, v) = (t[1] - t[0], t[2] - t[0]);
    let h = way.cross(v);
    let det = u.dot(h);
    if det.abs() < 1e-14 * u.length() * v.length() * way.length() {
        return None;
    }
    let s = p - t[0];
    let a = s.dot(h) / det;
    let q = s.cross(u);
    let b = way.dot(q) / det;
    (a >= 0.0 && b >= 0.0 && a + b <= 1.0).then(|| v.dot(q) / det)
}

fn point_to_triangle(p: DVec3, t: &[DVec3; 3]) -> f64 {
    let n = (t[1] - t[0]).cross(t[2] - t[0]);
    let size = n.length_squared();
    if size > 0.0 {
        let inside = (0..3).all(|k| {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            (b - a).cross(p - a).dot(n) >= 0.0
        });
        if inside {
            return (p - t[0]).dot(n).powi(2) / size;
        }
    }
    (0..3)
        .map(|k| {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let d = b - a;
            let s = match d.length_squared() {
                l if l > 0.0 => ((p - a).dot(d) / l).clamp(0.0, 1.0),
                _ => 0.0,
            };
            (a + d * s).distance_squared(p)
        })
        .fold(f64::INFINITY, f64::min)
}

/// The square of the distance between two lines' nearest points.
fn between_edges(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> f64 {
    let (u, v, w) = (b - a, d - c, a - c);
    let (uu, vv, uv, uw, vw) = (u.dot(u), v.dot(v), u.dot(v), u.dot(w), v.dot(w));
    let det = uu * vv - uv * uv;
    let mut s = match det > 1e-12 * uu * vv {
        true => ((uv * vw - vv * uw) / det).clamp(0.0, 1.0),
        false => 0.0,
    };
    let mut t = if vv > 0.0 { (uv * s + vw) / vv } else { 0.0 };
    if !(0.0..=1.0).contains(&t) {
        t = t.clamp(0.0, 1.0);
        s = if uu > 0.0 {
            ((uv * t - uw) / uu).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    (a + u * s).distance_squared(c + v * t)
}

/// Whether two triangles come within `reach` of one another.
fn within(a: &[DVec3; 3], b: &[DVec3; 3], reach: f64) -> bool {
    let most = reach * reach;
    let through = |x: &[DVec3; 3], y: &[DVec3; 3]| {
        (0..3).any(|k| {
            let (p, q) = (x[k], x[(k + 1) % 3]);
            crosses(p, q - p, y).is_some_and(|s| (0.0..=1.0).contains(&s))
        })
    };
    a.iter().any(|p| point_to_triangle(*p, b) <= most)
        || b.iter().any(|p| point_to_triangle(*p, a) <= most)
        || (0..3).any(|i| {
            (0..3).any(|j| between_edges(a[i], a[(i + 1) % 3], b[j], b[(j + 1) % 3]) <= most)
        })
        || through(a, b)
        || through(b, a)
}

/// A component's place as glam has one; none: where the body is.
fn place(m: Option<&Matrix>) -> DAffine3 {
    m.map_or(DAffine3::IDENTITY, |m| {
        let column = |k: usize| DVec3::new(m[k], m[4 + k], m[8 + k]);
        DAffine3::from_mat3_translation(
            DMat3::from_cols(column(0), column(1), column(2)),
            column(3),
        )
    })
}

/// What the meshes say of two bodies, each where its component is, asked for
/// those within `near` mm.
pub(crate) fn says(
    (a, at_a): (&Skin, Option<&Matrix>),
    (b, at_b): (&Skin, Option<&Matrix>),
    near: f64,
) -> Says {
    if a.nodes.is_empty() || b.nodes.is_empty() {
        return Says::Perhaps;
    }
    // b as a's own axes see it
    let to_a = place(at_a).inverse() * place(at_b);
    let turned = to_a.matrix3;
    let span = DMat3::from_cols(
        turned.x_axis.abs(),
        turned.y_axis.abs(),
        turned.z_axis.abs(),
    );
    let reach = near + a.out_by + b.out_by;
    let mut left = MOST;
    let mut todo = vec![(0usize, 0usize)];
    while let Some((i, j)) = todo.pop() {
        let (x, y) = (&a.nodes[i], &b.nodes[j]);
        let middle = to_a.transform_point3((y.low + y.high) * 0.5);
        let half = span * ((y.high - y.low) * 0.5);
        let (low, high) = (middle - half - reach, middle + half + reach);
        if low.cmpgt(x.high).any() || high.cmplt(x.low).any() {
            continue;
        }
        match (x.count, y.count) {
            (0, 0) if (x.high - x.low).max_element() >= half.max_element() * 2.0 => {
                todo.extend([(x.first as usize, j), (x.first as usize + 1, j)]);
            }
            (0, n) if n > 0 => todo.extend([(x.first as usize, j), (x.first as usize + 1, j)]),
            (_, 0) => todo.extend([(i, y.first as usize), (i, y.first as usize + 1)]),
            _ => {
                let its = |s: &Skin, n: &Node| {
                    let first = n.first as usize;
                    s.triangles[first..first + n.count as usize].to_vec()
                };
                let (p, q) = (its(a, x), its(b, y));
                for t in q {
                    let t = t.map(|c| to_a.transform_point3(c));
                    let (low, high) = (
                        t[0].min(t[1]).min(t[2]) - reach,
                        t[0].max(t[1]).max(t[2]) + reach,
                    );
                    for s in &p {
                        if low.cmpgt(s[0].max(s[1]).max(s[2])).any()
                            || high.cmplt(s[0].min(s[1]).min(s[2])).any()
                        {
                            continue;
                        }
                        left = left.saturating_sub(1);
                        if left == 0 || within(s, &t, reach) {
                            return Says::Perhaps;
                        }
                    }
                }
            }
        }
    }
    // their surfaces are apart: one is inside the other, or they are
    if !a.one || !b.one {
        return Says::Perhaps;
    }
    let of_b = a.holds(to_a.transform_point3(b.triangles[0][0]));
    let of_a = b.holds(to_a.inverse().transform_point3(a.triangles[0][0]));
    match (of_a, of_b) {
        (Some(false), Some(false)) => Says::Apart,
        _ => Says::Perhaps,
    }
}

/// The skins of the bodies being compared, kept from one request of a run to
/// the next and let go of as it ends.
#[derive(Default)]
pub(crate) struct Skins {
    kept: Vec<(Shape, Arc<Skin>)>,
    /// Which of them have a box beginning here: OCCT's shapes have no key
    /// of their own to look one up by.
    by_corner: std::collections::HashMap<[u64; 3], Vec<usize>>,
}

impl Skins {
    fn corner(low: &[f64; 3]) -> [u64; 3] {
        low.map(f64::to_bits)
    }

    pub(crate) fn get(&self, s: &NamedShape) -> Option<Arc<Skin>> {
        self.by_corner
            .get(&Self::corner(&box_of_shape(s).0))?
            .iter()
            .map(|i| &self.kept[*i])
            .find(|(k, _)| k.is_equal(&s.shape))
            .map(|(_, skin)| skin.clone())
    }

    /// Meshes those of `shapes` not meshed yet, side by side.
    pub(crate) fn mesh(&mut self, shapes: &[&NamedShape], cancel: &Cancel) {
        let mut new: Vec<&NamedShape> = vec![];
        let mut seen: std::collections::HashMap<_, Vec<usize>> = Default::default();
        for s in shapes {
            if self.get(s).is_some() {
                continue;
            }
            let alike = seen.entry(Self::corner(&box_of_shape(s).0)).or_default();
            if !alike.iter().any(|n| new[*n].shape.is_equal(&s.shape)) {
                alike.push(new.len());
                new.push(s);
            }
        }
        if new.is_empty() {
            return;
        }
        use rayon::prelude::*;
        let params: Vec<_> = new
            .par_iter()
            .map(|s| {
                let (low, high) = box_of_shape(s);
                let size = (0..3)
                    .map(|k| (high[k] - low[k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                cad_features::drawing_params((size / PER_SIZE).clamp(FINEST, COARSEST))
            })
            .collect();
        let each: Vec<_> = new
            .iter()
            .zip(&params)
            .map(|(s, p)| (&s.shape, p))
            .collect();
        let made = cad_occt::tessellate_each(&each, cancel);
        let skins: Vec<Skin> = new
            .par_iter()
            .zip(&params)
            .zip(made)
            .map(|((s, p), made)| match made {
                // a face with no triangles is a hole a body could go through
                // unseen: no skin, and it is compared as before
                Ok(t) if !t.face_corners.contains(&0) => {
                    // the triangles are 32-bit numbers, a hundredth out at 90 m
                    Skin::of(
                        &t.positions,
                        2.0 * p.deflection + 0.02,
                        s.topology.solids == 1,
                    )
                }
                _ => Skin::of(&[], 0.0, false),
            })
            .collect();
        if cancel.is_cancelled() {
            return;
        }
        for (s, skin) in new.iter().zip(skins) {
            let at = self.kept.len();
            self.kept.push((s.shape.clone(), Arc::new(skin)));
            self.by_corner
                .entry(Self::corner(&box_of_shape(s).0))
                .or_default()
                .push(at);
        }
    }
}
