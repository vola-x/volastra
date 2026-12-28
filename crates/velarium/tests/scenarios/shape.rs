//! The scenarios' shapes, generated: patches known exactly and the faces
//! beside their edges, each a map of two parameters, so every one is sampled,
//! faced and measured by the same code and no scenario has a path of its own.

use glam::DVec3;
use std::f64::consts::{FRAC_PI_2, PI};
use std::rc::Rc;
use velarium::Side;

/// A map of two parameters to a point.
pub type Map = Rc<dyn Fn(f64, f64) -> DVec3>;

/// A patch, `at(s, t)` over the unit square: s along the curves a skin joins,
/// t across from the first to the last; the surface wanted where a scenario
/// holds a result to it, else only where the edges come from.
#[derive(Clone)]
pub struct Shape {
    pub name: String,
    pub at: Map,
    /// Where along s the rows' curves hand on to the next (a chain's
    /// joints): each row is given as a part per stretch between.
    pub joints: Vec<f64>,
}

/// How a side is met.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// In position only, no face given.
    Contact,
    /// In position only, its face given as a hint, as Velar sends a side met
    /// in contact on a body (`contact: true`).
    Hinted,
    /// Tangent to its face.
    Tangent,
    /// Bending as its face does.
    Curvature,
}

/// A side's meeting: how, and the face beside it, `face(x, w)`: x along the
/// edge as the patch runs (s for a row, t for a column), w = 0 on the edge and
/// growing away from the patch. None is the patch itself carried on past the
/// edge.
#[derive(Clone)]
pub struct Meet {
    pub how: How,
    pub face: Option<Map>,
}

impl Meet {
    pub fn on(how: How) -> Meet {
        Meet { how, face: None }
    }

    pub fn by(how: How, face: Map) -> Meet {
        Meet {
            how,
            face: Some(face),
        }
    }
}

/// The cone between arcs of radius `r0` at y = 0 and `r1` at y = `len`, over
/// `sweep` radians about the y axis, even about +z (a half pipe at π); a
/// cylinder where the radii are one.
pub fn cone(r0: f64, r1: f64, len: f64, sweep: f64) -> Shape {
    Shape {
        name: format!(
            "cone r {r0}..{r1} len {len} sweep {:.0}°",
            sweep.to_degrees()
        ),
        at: Rc::new(move |s, t| {
            let r = r0 + (r1 - r0) * t;
            let a = (PI - sweep) / 2.0 + sweep * s;
            DVec3::new(-r * a.cos(), len * t, r * a.sin())
        }),
        joints: vec![],
    }
}

/// The frustum between a rectangle `w` by `h` with its corners rounded to `r`
/// at y = 0 and the same `k` times as big at y = `len`, about the y axis: a
/// ring of lines and quarter arcs, each tangent to the next and its curvature
/// jumping there, the curves its joints. It starts `start` of the way round
/// from the start of its bottom line, so at a joint at 0 and inside a line
/// else; s runs round it by length, so the straight joins of its two rings
/// are it.
pub fn rounded_frustum(w: f64, h: f64, r: f64, k: f64, len: f64, start: f64) -> Shape {
    let mut c = rounded_band(w, h, r, k, len, start, start + 1.0);
    c.name = format!("rounded frustum {w} x {h} r {r} to x{k} len {len} from {start}");
    c
}

/// A band of [`rounded_frustum`], from `from` of the way round its ring to
/// `to`: its rows runs of lines and arcs, its columns the straight joins of
/// their ends.
pub fn rounded_band(w: f64, h: f64, r: f64, k: f64, len: f64, from: f64, to: f64) -> Shape {
    let (a, b, q) = (w - 2.0 * r, h - 2.0 * r, FRAC_PI_2 * r);
    // each run's length, round from the bottom line's left end
    let runs = [a, q, b, q, a, q, b, q];
    let whole: f64 = runs.iter().sum();
    let profile = move |d: f64| -> (f64, f64) {
        let mut d = d.rem_euclid(whole);
        let (cx, cz) = (w / 2.0 - r, h / 2.0 - r);
        for (i, run) in runs.iter().enumerate() {
            if d <= *run || i == 7 {
                let f = d / run;
                return match i {
                    0 => (-cx + a * f, -h / 2.0),
                    2 => (w / 2.0, -cz + b * f),
                    4 => (cx - a * f, h / 2.0),
                    6 => (-w / 2.0, cz - b * f),
                    _ => {
                        let (ox, oz) = [(cx, -cz), (cx, cz), (-cx, cz), (-cx, -cz)][i / 2];
                        let angle = -FRAC_PI_2 + FRAC_PI_2 * (i / 2) as f64 + FRAC_PI_2 * f;
                        (ox + r * angle.cos(), oz + r * angle.sin())
                    }
                };
            }
            d -= run;
        }
        unreachable!("the last run takes what is left")
    };
    // where the runs hand on, along s, every time round the band reaches
    let span = to - from;
    let mut joints: Vec<f64> = vec![];
    let mut at = 0.0;
    for turn in -1..=2 {
        for run in runs {
            at += run;
            let s = (turn as f64 + at / whole - from) / span;
            if s > 1e-9 && s < 1.0 - 1e-9 {
                joints.push(s);
            }
        }
        at = 0.0;
    }
    joints.sort_by(f64::total_cmp);
    joints.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
    Shape {
        name: format!("rounded band {w} x {h} r {r} to x{k} len {len} from {from} to {to}"),
        at: Rc::new(move |s, t| {
            let (x, z) = profile((from + s * span) * whole);
            let scale = 1.0 + (k - 1.0) * t;
            DVec3::new(x * scale, len * t, z * scale)
        }),
        joints,
    }
}

/// A ring of ellipses swelling unevenly up z, each leaning about y by
/// `lean` degrees times its t: the gaps between its sections differ round
/// it, so two halves of it, as the mean over each, are spaced differently.
pub fn leaning_ring(lean: f64) -> Shape {
    Shape {
        name: format!("leaning ring {lean}°"),
        at: Rc::new(move |s, t| {
            let a = std::f64::consts::TAU * s;
            let (rx, ry) = (30.0 + 12.0 * t * t, 18.0 + 6.0 * t);
            let (x, y) = (rx * a.cos(), ry * a.sin());
            DVec3::new(x, y, 45.0 * t + (lean * t).to_radians().tan() * x)
        }),
        joints: vec![],
    }
}

/// The part of `shape` from `a` to `b` along s, its joints with it.
pub fn part_of(shape: &Shape, a: f64, b: f64) -> Shape {
    let at = shape.at.clone();
    Shape {
        name: format!("{} from s {a} to {b}", shape.name),
        at: Rc::new(move |s, t| at(a + (b - a) * s, t)),
        joints: (shape.joints.iter())
            .map(|j| (j - a) / (b - a))
            .filter(|j| *j > 1e-9 && *j < 1.0 - 1e-9)
            .collect(),
    }
}

/// A face beside a row, `face(x, w)`, for the part of it from `a` to `b`.
pub fn part_of_face(face: &Map, a: f64, b: f64) -> Map {
    let face = face.clone();
    Rc::new(move |x, w| face(a + (b - a) * x, w))
}

/// A translational surface over the rectangle `w` by `h`: a wave along x
/// carried along a wave along y, each curve across it a copy of the others,
/// so the straight joins between any two of them are it.
pub fn translational(w: f64, h: f64, a: f64, b: f64) -> Shape {
    Shape {
        name: format!("translational {w} x {h} waves {a}, {b}"),
        at: Rc::new(move |s, t| {
            let (x, y) = (w * (s - 0.5), h * (t - 0.5));
            DVec3::new(x, y, a * (PI * s).sin() + b * (1.5 * PI * t).cos())
        }),
        joints: vec![],
    }
}

/// The biquadratic dome over the rectangle `w` by `h`, `rise` high at its
/// middle and flat on its edges: a parabola each way, so the curves through
/// its middle and its edges blend into it exactly, and the Coons patch of
/// its edges is flat.
pub fn biquadratic(w: f64, h: f64, rise: f64) -> Shape {
    Shape {
        name: format!("biquadratic dome {w} x {h} rise {rise}"),
        at: Rc::new(move |s, t| {
            let (x, y) = (w * (s - 0.5), h * (t - 0.5));
            DVec3::new(x, y, rise * 16.0 * s * (1.0 - s) * t * (1.0 - t))
        }),
        joints: vec![],
    }
}

/// A bump over the rectangle `w` by `h`, `rise` high, a hump along x times a
/// hump along y standing on a ridge: two of its edges curve up, but the
/// joins between them do not bulge as it does.
pub fn bump(w: f64, h: f64, rise: f64) -> Shape {
    Shape {
        name: format!("bump {w} x {h} rise {rise}"),
        at: Rc::new(move |s, t| {
            let (x, y) = (w * (s - 0.5), h * (t - 0.5));
            let hump = (PI * s).sin() * (0.3 + 0.7 * (PI * t).sin());
            DVec3::new(x, y, rise * hump)
        }),
        joints: vec![],
    }
}

/// The Gordon surface of `shape`'s curves at s in `us` and at t in `vs`
/// (0 and 1 among each), at their own parameters: the curves along t
/// blended across by the Lagrange polynomials through `us`, those along s
/// by those through `vs`, less where they cross blended both ways. It
/// passes through every one of the curves.
pub fn gordon(shape: &Shape, us: &[f64], vs: &[f64]) -> Shape {
    let lagrange = |nodes: &[f64], k: usize, x: f64| {
        (0..nodes.len())
            .filter(|&j| j != k)
            .map(|j| (x - nodes[j]) / (nodes[k] - nodes[j]))
            .product::<f64>()
    };
    let (at, us, vs) = (shape.at.clone(), us.to_vec(), vs.to_vec());
    Shape {
        name: format!(
            "the Gordon surface of {} through {us:?} and {vs:?}",
            shape.name
        ),
        at: Rc::new(move |s, t| {
            let mut p = DVec3::ZERO;
            for (k, &u) in us.iter().enumerate() {
                p += at(u, t) * lagrange(&us, k, s);
            }
            for (l, &v) in vs.iter().enumerate() {
                p += at(s, v) * lagrange(&vs, l, t);
                for (k, &u) in us.iter().enumerate() {
                    p -= at(u, v) * (lagrange(&us, k, s) * lagrange(&vs, l, t));
                }
            }
            p
        }),
        joints: vec![],
    }
}

/// A patch of the sphere of radius `r` about the origin over the square
/// [-w/2, w/2] x [-h/2, h/2] of x and y, its top.
pub fn sphere(r: f64, w: f64, h: f64) -> Shape {
    Shape {
        name: format!("sphere r {r} hole {w} x {h}"),
        at: Rc::new(move |s, t| {
            let (x, y) = (w * (s - 0.5), h * (t - 0.5));
            DVec3::new(x, y, (r * r - x * x - y * y).sqrt())
        }),
        joints: vec![],
    }
}

/// The stadium a wing's section is here, `(point, outward normal)` at s: its
/// top flat from x = `flat` back to 0 at z = `rho`, round the nose of radius
/// `rho` about the y axis, its bottom flat out again; s split where it would
/// be at even length for the nose radius `split` (so stadiums of one flat and
/// different noses run together).
fn stadium(flat: f64, rho: f64, split: f64, s: f64) -> (DVec3, DVec3) {
    let s1 = flat / (2.0 * flat + PI * split);
    // with no flats the round alone, carried on past its ends (so a face's
    // derivatives there are the round's)
    if flat > 0.0 && s < s1 {
        let x = flat * (1.0 - s / s1);
        (DVec3::new(x, 0.0, rho), DVec3::Z)
    } else if flat > 0.0 && s > 1.0 - s1 {
        let x = flat * (s - (1.0 - s1)) / s1;
        (DVec3::new(x, 0.0, -rho), DVec3::NEG_Z)
    } else {
        let a = FRAC_PI_2 + PI * (s - s1) / (1.0 - 2.0 * s1);
        let m = DVec3::new(a.cos(), 0.0, a.sin());
        (m * rho, m)
    }
}

/// Where the stadium's flats meet its nose, along s.
fn stadium_joints(flat: f64, split: f64) -> Vec<f64> {
    let s1 = flat / (2.0 * flat + PI * split);
    vec![s1, 1.0 - s1]
}

/// A rolling ball's fillet of radius `rb` between a wall (the plane y = 0) and
/// a wing (a stadium of flats `flat` and nose radius `nose` carried along y):
/// round the flats a quarter cylinder, round the nose a quarter torus. t runs
/// from the wall (0) to the wing (1). With it the wall beside its first row
/// and the wing beside its last, as faces.
pub fn fillet(nose: f64, rb: f64, flat: f64) -> (Shape, Map, Map) {
    let shape = Shape {
        name: format!("fillet nose {nose} ball {rb} flats {flat}"),
        at: Rc::new(move |s, t| {
            let (c, m) = stadium(flat, nose, nose, s);
            let phi = FRAC_PI_2 * t;
            c + m * (rb * (1.0 - phi.sin())) + DVec3::Y * (rb * (1.0 - phi.cos()))
        }),
        joints: stadium_joints(flat, nose),
    };
    let wall: Map = Rc::new(move |s, w| {
        let (c, m) = stadium(flat, nose, nose, s);
        c + m * (rb + w)
    });
    let wing: Map = Rc::new(move |s, w| stadium(flat, nose, nose, s).0 + DVec3::Y * (rb + w));
    (shape, wall, wing)
}

/// A wing's root and the hole in a wall it is joined to. The
/// wall is the plane y = 0 and the hole in it a stadium of nose radius `hole`;
/// the wing is a stadium of nose radius `nose` about the same axis, carried
/// away from the wall raked `sweep` degrees (along x: back if more than 0,
/// forward if less) and cut level at height `rise`. s runs round both from
/// the top flat's far end, the noses' tips at 0.5; t from the hole (0) to the
/// wing (1). With it the wall beside the hole and the wing past its cut, as
/// faces.
///
/// Each line across (a guide is one) leaves the wall along it and arrives up
/// the wing, a cubic whose control points lie two fifths of the way across
/// from each end, as an arc's do; round the hole's nose it leaves the wall
/// sooner, at half the nose's radius, since the lines out of the nose meet
/// at the whole of it and no surface tangent to the wall lies along the wall
/// to there.
///
/// Three things of a real root are in it: the hole's nose is tighter than
/// the join is long, so the lines leaving it square within the wall run
/// together before a join that leaves the wall as an arc would has left it;
/// raked, the wing's own lines turn through its leading edge (running
/// together there if it is raked forward); and the way across to the hole,
/// laid into the wing, leans along the flats and not at all at the leading
/// edge.
pub fn root(nose: f64, hole: f64, rise: f64, sweep: f64, flat: f64) -> (Shape, Map, Map) {
    let rake = sweep.to_radians();
    let up = DVec3::new(rake.sin(), rake.cos(), 0.0);
    let wing_at = move |s: f64| stadium(flat, nose, hole, s).0 + up * (rise / rake.cos());
    let joint = stadium_joints(flat, hole)[0];
    let shape = Shape {
        name: format!("root nose {nose} hole {hole} rise {rise} swept {sweep}° flats {flat}"),
        at: Rc::new(move |s, t| {
            let (p0, m) = stadium(flat, hole, hole, s);
            let p1 = wing_at(s);
            let arc = 0.4 * p0.distance(p1);
            // how far along the flats from the nose, 0 round the nose itself
            let along = flat * ((joint - s).max(s - (1.0 - joint)).max(0.0) / joint);
            let w = (along / (4.0 * hole)).min(1.0);
            let sooner = hole / 2.0 + (arc - hole / 2.0).max(0.0) * (w * w * (3.0 - 2.0 * w));
            let (c0, c1) = (p0 - m * sooner.min(arc), p1 - up * arc);
            let r = 1.0 - t;
            p0 * (r * r * r) + c0 * (3.0 * r * r * t) + c1 * (3.0 * r * t * t) + p1 * (t * t * t)
        }),
        joints: stadium_joints(flat, hole),
    };
    let wall: Map = Rc::new(move |s, w| {
        let (c, m) = stadium(flat, hole, hole, s);
        c + m * w
    });
    let wing: Map = Rc::new(move |s, w| wing_at(s) + up * w);
    (shape, wall, wing)
}

/// Half an ellipse in the plane y = 0, `(point, outward normal)` at s: from
/// its top at x = `back` round its nose, `a` ahead of that, to its bottom at
/// x = `back` again, `b` its half height. Its curvature has no step (a
/// stadium's has one where each flat meets the nose).
fn half_ellipse(back: f64, a: f64, b: f64, s: f64) -> (DVec3, DVec3) {
    let t = FRAC_PI_2 + PI * s;
    (
        DVec3::new(back + a * t.cos(), 0.0, b * t.sin()),
        DVec3::new(t.cos() / a, 0.0, t.sin() / b).normalize(),
    )
}

/// [`root`] with sections whose curvature has no step, as a real wing's has
/// none: the hole and the wing are half ellipses `chord` long (the hole's
/// longer by its nose's radius), their noses of radius `hole` and `nose`. On
/// it a ripple in the join is the join's own: on [`root`] every row of the
/// join rings where the flats meet the noses, whatever joins them.
pub fn faired_root(nose: f64, hole: f64, rise: f64, sweep: f64, chord: f64) -> (Shape, Map, Map) {
    let rake = sweep.to_radians();
    let up = DVec3::new(rake.sin(), rake.cos(), 0.0);
    // an ellipse's nose has the radius b² / a
    let (aw, bw) = (chord, (nose * chord).sqrt());
    let ah = chord + hole;
    let bh = (hole * ah).sqrt();
    let hole_at = move |s: f64| half_ellipse(chord, ah, bh, s);
    let wing_at = move |s: f64| half_ellipse(chord, aw, bw, s).0 + up * (rise / rake.cos());
    let shape = Shape {
        name: format!(
            "faired root nose {nose} hole {hole} rise {rise} swept {sweep}° chord {chord}"
        ),
        at: Rc::new(move |s, t| {
            let (p0, m) = hole_at(s);
            let p1 = wing_at(s);
            let arc = 0.4 * p0.distance(p1);
            // how far back from the hole's nose, along the chord
            let along = ah * (1.0 + (FRAC_PI_2 + PI * s).cos());
            let w = (along / (4.0 * hole)).min(1.0);
            let sooner = hole / 2.0 + (arc - hole / 2.0).max(0.0) * (w * w * (3.0 - 2.0 * w));
            let (c0, c1) = (p0 - m * sooner.min(arc), p1 - up * arc);
            let r = 1.0 - t;
            p0 * (r * r * r) + c0 * (3.0 * r * r * t) + c1 * (3.0 * r * t * t) + p1 * (t * t * t)
        }),
        joints: vec![],
    };
    let wall: Map = Rc::new(move |s, w| {
        let (c, m) = hole_at(s);
        c + m * w
    });
    let wing: Map = Rc::new(move |s, w| wing_at(s) + up * w);
    (shape, wall, wing)
}

/// A strip between a half circle of radius 10 at y = 0 and one that leaves
/// it at its first end and opens out to radius 24 at y = `len` by its last: the
/// rows meet at one end.
pub fn wedge(len: f64) -> Shape {
    Shape {
        name: format!("wedge len {len}"),
        at: Rc::new(move |s, t| {
            let a = PI * s;
            let r = 10.0 + 14.0 * t * s;
            DVec3::new(-r * a.cos(), len * t * s, r * a.sin())
        }),
        joints: vec![],
    }
}

/// A strip between two stadiums (flats `flat` long beside a half round),
/// of radius `r0` at y = 0 and `r1` at y = `len`: with no flats, two half
/// circles. Only where its edges are: what lies between is for the ends to
/// say.
pub fn strip(flat: f64, r0: f64, r1: f64, len: f64) -> Shape {
    Shape {
        name: format!("strip flats {flat} r {r0}..{r1} len {len}"),
        at: Rc::new(move |s, t| {
            let (a, b) = (stadium(flat, r0, r0, s).0, stadium(flat, r1, r1, s).0);
            a.lerp(b, t) + DVec3::Y * (len * t)
        }),
        joints: if flat > 0.0 {
            stadium_joints(flat, r0)
        } else {
            vec![]
        },
    }
}

/// The face beside the shape's row at t leaving it towards the other row,
/// turned out by `flare` degrees from the y axis: a ruled face, away from
/// the strip.
pub fn flared(shape: &Shape, t: f64, flare: f64) -> Map {
    let at = shape.at.clone();
    let other = 1.0 - t;
    Rc::new(move |s, w| {
        let p = at(s, t);
        let h = 1e-6;
        let along = (at(s + h, t) - at(s - h, t)).normalize();
        let across = at(s, other) - p;
        let across = (across - along * along.dot(across)).normalize();
        let mut out = along.cross(across).normalize();
        if out.dot(DVec3::new(p.x, 0.0, p.z)) < 0.0 {
            out = -out;
        }
        let (c, sn) = (flare.to_radians().cos(), flare.to_radians().sin());
        p - (across * c + out * sn) * w
    })
}

/// The patch carried on past its edge: past row t = 0 or 1 when `row`, else
/// past column s = 0 or 1, as a face `(x, w)`.
pub fn continuing(shape: &Shape, row: bool, end: f64) -> Map {
    let at = shape.at.clone();
    let out = if end == 0.0 { -1.0 } else { 1.0 };
    if row {
        Rc::new(move |s, w| at(s, end + out * w))
    } else {
        Rc::new(move |t, w| at(end + out * w, t))
    }
}

/// Where along an edge `edge(x)`, x from `a` to `b`, it is sampled: every two
/// degrees it turns, and at least every sixty-fourth of its length, each
/// `fine` times as often; the same places whichever way it is run, so a curve
/// given the other way round is the same points in the other order.
pub fn stations(edge: &dyn Fn(f64) -> DVec3, a: f64, b: f64, fine: f64) -> Vec<f64> {
    if a > b {
        let mut kept = stations(edge, b, a, fine);
        kept.reverse();
        return kept;
    }
    let n = 8192;
    let xs: Vec<f64> = (0..=n).map(|k| a + (b - a) * k as f64 / n as f64).collect();
    let ps: Vec<DVec3> = xs.iter().map(|x| edge(*x)).collect();
    let total: f64 = ps.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut kept = vec![a];
    let (mut turned, mut run) = (0.0, 0.0);
    for k in 1..n {
        let (d0, d1) = (ps[k] - ps[k - 1], ps[k + 1] - ps[k]);
        turned += d0.angle_between(d1).to_degrees();
        run += d0.length();
        if turned >= 2.0 / fine || run >= total / (64.0 * fine) {
            kept.push(xs[k]);
            (turned, run) = (0.0, 0.0);
        }
    }
    kept.push(b);
    kept
}

/// Derivatives of `f` at (x, w) by central differences: f_x, f_w, f_xx,
/// f_xw, f_ww.
fn derivatives(f: &dyn Fn(f64, f64) -> DVec3, x: f64, w: f64) -> [DVec3; 5] {
    let (h, k) = (1e-6, 1e-4);
    let fx = (f(x + h, w) - f(x - h, w)) / (2.0 * h);
    let fw = (f(x, w + h) - f(x, w - h)) / (2.0 * h);
    let c = f(x, w);
    let fxx = (f(x + k, w) - c * 2.0 + f(x - k, w)) / (k * k);
    let fww = (f(x, w + k) - c * 2.0 + f(x, w - k)) / (k * k);
    let fxw =
        (f(x + k, w + k) - f(x + k, w - k) - f(x - k, w + k) + f(x - k, w - k)) / (4.0 * k * k);
    [fx, fw, fxx, fxw, fww]
}

/// A face's normal, the way into it square to the edge, and its second
/// fundamental form against that normal as Velarium takes it (the symmetric
/// 3 x 3 tensor's xx, xy, xz, yy, yz, zz), on the edge at x, of the stretch
/// between `lo` and `hi` (the form read just inside it, so a joint where the
/// face's bend jumps gives each side its own).
pub fn face_at(
    face: &dyn Fn(f64, f64) -> DVec3,
    x: f64,
    lo: f64,
    hi: f64,
) -> (DVec3, DVec3, [f64; 6]) {
    let [fx, fw, ..] = derivatives(face, x, 0.0);
    let n = fx.cross(fw).normalize();
    let along = fx.normalize();
    let beside = (fw - along * along.dot(fw)).normalize();
    let inside = x.clamp(lo.min(hi) + 2e-4, lo.max(hi) - 2e-4);
    let [fx, fw, fxx, fxw, fww] = derivatives(face, inside, 0.0);
    // the form in the face's parameters, then as a tensor in space: J G⁻¹ II
    // G⁻¹ Jᵀ, so that for w = J a, wᵀ A w = aᵀ II a
    let (l, m, nn) = (fxx.dot(n), fxw.dot(n), fww.dot(n));
    let (e, f, g) = (fx.dot(fx), fx.dot(fw), fw.dot(fw));
    let det = e * g - f * f;
    let gi = [[g / det, -f / det], [-f / det, e / det]];
    let ii = [[l, m], [m, nn]];
    let mul = |a: [[f64; 2]; 2], b: [[f64; 2]; 2]| {
        [
            [
                a[0][0] * b[0][0] + a[0][1] * b[1][0],
                a[0][0] * b[0][1] + a[0][1] * b[1][1],
            ],
            [
                a[1][0] * b[0][0] + a[1][1] * b[1][0],
                a[1][0] * b[0][1] + a[1][1] * b[1][1],
            ],
        ]
    };
    let k = mul(mul(gi, ii), gi);
    let j = [fx, fw];
    let t = |r: usize, c: usize| {
        let mut sum = 0.0;
        for a in 0..2 {
            for b in 0..2 {
                sum += j[a][r] * k[a][b] * j[b][c];
            }
        }
        sum
    };
    (
        n,
        beside,
        [t(0, 0), t(0, 1), t(0, 2), t(1, 1), t(1, 2), t(2, 2)],
    )
}

/// The patch's normal at (s, t), S_s x S_t.
pub fn normal(shape: &Shape, s: f64, t: f64) -> DVec3 {
    let (at, h) = (&shape.at, 1e-6);
    let ds = at(s + h, t) - at(s - h, t);
    let dt = at(s, t + h) - at(s, t - h);
    ds.cross(dt).normalize()
}

/// The side along `edge(x)` from x = `a` to `b` (either way), met as `meet`
/// with `face` (in the same x), each face's normal turned to the side of
/// `up(x)`, as a solid's faces all point out of it.
pub fn side(
    edge: &dyn Fn(f64) -> DVec3,
    a: f64,
    b: f64,
    how: How,
    face: &Map,
    up: &dyn Fn(f64) -> DVec3,
    fine: f64,
) -> Side {
    let xs = stations(edge, a, b, fine);
    let points = xs.iter().map(|x| edge(*x)).collect();
    let faced: Vec<_> = xs
        .iter()
        .map(|x| {
            let (n, beside, f) = face_at(&**face, *x, a, b);
            if n.dot(up(*x)) < 0.0 {
                (-n, beside, f.map(|v| -v))
            } else {
                (n, beside, f)
            }
        })
        .collect();
    let given = how != How::Contact;
    Side {
        points,
        normals: given.then(|| faced.iter().map(|f| f.0).collect()),
        beside: given.then(|| faced.iter().map(|f| f.1).collect()),
        curvature: (how == How::Curvature).then(|| faced.iter().map(|f| f.2).collect()),
        params: None,
        knots: None,
        degree: None,
        contact: how == How::Hinted,
    }
}

/// A face square to `face` along the same edge: the face turned a quarter
/// about the edge, as a body met in contact may be.
pub fn turned(face: Map) -> Map {
    Rc::new(move |x, w| {
        let [fx, fw, ..] = derivatives(&*face, x, 0.0);
        let n = fx.cross(fw).normalize();
        face(x, 0.0) + n * (w * fw.length())
    })
}
