//! The shapes a FreeCAD file keeps of its steps: read, compared with what the
//! engine built, and the elements its references number found on ours.

use cad_features::rematch::{BodyIndex, find};
use cad_occt::geom::{Surface, SurfaceHandle};
use cad_occt::{Kind, MassProps, Shape};
use std::sync::OnceLock;

/// How far apart two shapes' surfaces may be and still be one shape, mm: a
/// hundredth of what a workshop can hold, and well over what two builds of the
/// same fillet, or a number saved with six decimals, differ by.
const NEAR: f64 = 1e-3;

/// A step's shape as the file keeps it.
pub(super) struct Saved {
    pub shape: Shape,
    mass: OnceLock<Option<MassProps>>,
    carried: OnceLock<Option<Vec<Carrier>>>,
    index: OnceLock<BodyIndex>,
}

/// The most points looked at on one shape, each a search of the other's faces.
const MOST_POINTS: usize = 1500;

/// The faces of a shape that lie on one surface, together: what the surface is,
/// their area, and where its middle is.
struct Carrier {
    what: u8,
    /// Its numbers: where it is (mm), then the way it runs, then its sizes.
    place: [f64; 3],
    way: [f64; 3],
    sizes: [f64; 2],
    area: f64,
    /// The middle of the area, times it.
    moment: [f64; 3],
    faces: Vec<Shape>,
}

/// The way an axis runs, whichever way round it was said.
fn one_way(v: [f64; 3]) -> [f64; 3] {
    let first = v.iter().copied().find(|x| x.abs() > 1e-6).unwrap_or(1.0);
    v.map(|x| x * first.signum())
}

/// What a surface is, by numbers that say it one way: none for one that has no
/// such numbers (a spline's), which are taken all together.
fn said(s: &Surface) -> (u8, [f64; 3], [f64; 3], [f64; 2]) {
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    // the point of a line nearest the origin
    let foot = |p: [f64; 3], d: [f64; 3]| {
        let along = dot(p, d);
        [0, 1, 2].map(|i| p[i] - along * d[i])
    };
    match s {
        Surface::Plane { frame } => {
            let n = frame.z;
            let off = dot(frame.origin, n);
            (1, n.map(|x| x * off), one_way(n), [0.0; 2])
        }
        Surface::Cylinder { frame, radius } => (
            2,
            foot(frame.origin, frame.z),
            one_way(frame.z),
            [*radius, 0.0],
        ),
        Surface::Cone {
            frame,
            radius,
            semi_angle,
        } => {
            let up = -radius / semi_angle.tan();
            let tip = [0, 1, 2].map(|i| frame.origin[i] + up * frame.z[i]);
            (3, tip, one_way(frame.z), [semi_angle.abs(), 0.0])
        }
        Surface::Sphere { frame, radius } => (4, frame.origin, [0.0; 3], [*radius, 0.0]),
        Surface::Torus {
            frame,
            major,
            minor,
        } => (5, frame.origin, one_way(frame.z), [*major, *minor]),
        Surface::Trimmed { basis, .. } => said(basis),
        _ => (0, [0.0; 3], [0.0; 3], [0.0; 2]),
    }
}

/// The surfaces a shape's `faces` lie on; none where one cannot be read, or
/// there are too many to gather.
fn carriers(faces: Vec<Shape>) -> Option<Vec<Carrier>> {
    let mut out: Vec<Carrier> = vec![];
    for face in faces {
        // each by itself: asked of the whole, every one is looked for among all
        let surface = SurfaceHandle::of_face(&face, 1).ok()?.describe().ok()?;
        let (what, place, way, sizes) = said(&surface);
        let (area, middle) = face.face_props(1).ok()?;
        let one = Carrier {
            what,
            place,
            way,
            sizes,
            area,
            moment: middle.map(|x| x * area),
            faces: vec![face],
        };
        if let Some(c) = out.iter_mut().find(|c| c.is(&one)) {
            c.area += area;
            c.moment = [0, 1, 2].map(|k| c.moment[k] + one.moment[k]);
            c.faces.extend(one.faces);
        } else if out.len() < 5000 {
            out.push(one);
        } else {
            return None;
        }
    }
    Some(out)
}

impl Carrier {
    /// Whether two say one surface.
    fn is(&self, o: &Carrier) -> bool {
        self.what == o.what
            && dist(self.place, o.place) <= NEAR
            && dist(self.way, o.way) <= 1e-5
            && self
                .sizes
                .iter()
                .zip(&o.sizes)
                .all(|(a, b)| (a - b).abs() <= NEAR)
    }
}

/// The faces of two shapes `size` across that are not on surfaces both have,
/// as much of each and in the same place; with `strict`, all those on a surface
/// with no numbers of its own too.
fn unlike(a: &[Carrier], b: &[Carrier], size: f64, strict: bool) -> [Vec<Shape>; 2] {
    // a sliver is no difference
    let least = NEAR * size;
    let mut left: Vec<&Carrier> = b.iter().collect();
    let mut out = [vec![], vec![]];
    for c in a {
        let same = left.iter().position(|o| {
            let room = (1e-5 * c.area).max(least);
            o.is(c)
                && !(strict && c.what == 0)
                && (c.area - o.area).abs() <= room
                && dist(c.moment, o.moment) <= room * size.max(1.0) + 1e-6 * c.area * size
        });
        match same {
            Some(at) => {
                left.swap_remove(at);
            }
            None if c.area > least => out[0].extend(c.faces.iter().cloned()),
            None => {}
        }
    }
    let left = left.into_iter().filter(|c| c.area > least);
    out[1] = left.flat_map(|c| c.faces.iter().cloned()).collect();
    out
}

/// A shape's faces, each by itself: how far a point is from them is then told
/// from its skin, not nothing for one within it. Lines beside the faces (a
/// window's opening drawn in it) are no part of what a body is.
/// Those of `points` that are on none of the faces whose own box they are in.
fn none_near(points: Vec<[f64; 3]>, faces: &[Shape], near: f64) -> Vec<[f64; 3]> {
    let mut met = vec![false; points.len()];
    for face in faces {
        let Ok((low, high)) = face.bound_box() else {
            continue;
        };
        let inside = |p: &[f64; 3]| (0..3).all(|i| p[i] >= low[i] - near && p[i] <= high[i] + near);
        let mine: Vec<usize> = (0..points.len())
            .filter(|i| !met[*i] && inside(&points[*i]))
            .collect();
        let at: Vec<[f64; 3]> = mine.iter().map(|i| points[*i]).collect();
        // (one that cannot be measured is left to the whole skin)
        for (i, d) in mine.iter().zip(face.distances_of(&at).unwrap_or_default()) {
            met[*i] = (0.0..=near).contains(&d);
        }
    }
    let mut met = met.into_iter();
    points
        .into_iter()
        .filter(|_| met.next() != Some(true))
        .collect()
}

fn faces_of(shape: &Shape) -> Vec<Shape> {
    fn gather(s: &Shape, depth: usize, out: &mut Vec<Shape>) {
        const FACE: u8 = 4;
        match s.shape_type() {
            FACE => out.push(s.clone()),
            t if t < FACE && depth <= 64 => {
                for c in s.children().unwrap_or_default() {
                    gather(&c, depth + 1, out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    gather(shape, 0, &mut out);
    out
}

/// A shape from an entry of the file: OCCT's text, or its binary form.
pub(super) fn read(bytes: &[u8]) -> Result<Shape, String> {
    let head = &bytes[..bytes.len().min(64)];
    let text = head.is_ascii() && {
        let head = String::from_utf8_lossy(head);
        head.contains("DBRep_DrawableShape") || head.contains("CASCADE Topology")
    };
    if text {
        Shape::from_brep_text(&String::from_utf8_lossy(bytes))
    } else {
        Shape::from_freecad_binary(bytes)
    }
    .map_err(|e| e.to_string())
}

/// A shape put where `p` says.
pub(super) fn moved(shape: &Shape, p: &cad_fcstd::Placement) -> Result<Shape, String> {
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| p.turned(a));
    let mut m: cad_occt::Matrix = [0.0; 12];
    for row in 0..3 {
        for (column, axis) in axes.iter().enumerate() {
            m[4 * row + column] = axis[row];
        }
        m[4 * row + 3] = p.at[row];
    }
    cad_occt::solids::moved(shape, m).map_err(|e| e.to_string())
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter()
        .zip(&b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt()
}

impl Saved {
    pub fn new(shape: Shape) -> Saved {
        Saved {
            shape,
            mass: OnceLock::new(),
            carried: OnceLock::new(),
            index: OnceLock::new(),
        }
    }

    pub fn index(&self) -> &BodyIndex {
        self.index.get_or_init(|| BodyIndex::new("", &self.shape))
    }

    fn mass(&self) -> Option<&MassProps> {
        self.mass
            .get_or_init(|| self.shape.mass_properties().ok())
            .as_ref()
    }

    /// Whether `ours`, all together, is this shape; what differs, for the log
    /// and the measuring program, where it is not.
    ///
    /// Two shapes are one where the material weighs the same, spread the same
    /// way (volume, centre, inertia), inside the same skin (area, box), each to
    /// what [`NEAR`] over the whole skin comes to, and each surface (a plane, a
    /// cylinder's) carries as much of the skin, in the same place. Faces are not
    /// counted one for one: one build joins two that lie in one plane, another
    /// cuts one at a seam, and the shape is the same. Where the surfaces are not
    /// said alike (one build's plane is another's spline), points all over each
    /// are on the other: the numbers alone would pass a small face in the wrong
    /// place.
    pub fn matches(&self, ours: &[Shape]) -> Result<(), String> {
        let together;
        let ours = match ours {
            [] => return Err("nothing was built".into()),
            [one] => one,
            many => {
                together = Shape::compound(many).map_err(|e| e.to_string())?;
                &together
            }
        };
        let solid = self.shape.solids() > 0;
        if (ours.solids() > 0) != solid {
            return Err("one is solid, the other a surface".into());
        }
        let theirs = self.mass().ok_or("the file's shape cannot be weighed")?;
        let mass = ours.mass_properties().map_err(|e| e.to_string())?;
        let size = dist(theirs.low, theirs.high).max(1e-3);
        // what the numbers of one shape built twice differ by: a skin a tenth
        // of NEAR thick, or a millionth, whichever is more
        let skin = (theirs.area * NEAR * 0.1).max(1e-6 * theirs.volume.abs());
        let off = |what: &str, a: f64, b: f64| Err(format!("{what} {a:.6} is not {b:.6}"));
        // open faces hold nothing: what they weigh is chance, and the middle
        // of it, but where each surface has its area is looked at below
        if solid && (mass.volume - theirs.volume).abs() > skin {
            return off("volume", mass.volume, theirs.volume);
        }
        let area = (theirs.area * 1e-5).max(size * NEAR);
        if (mass.area - theirs.area).abs() > area {
            return off("area", mass.area, theirs.area);
        }
        let near = NEAR.max(1e-6 * size);
        if solid && dist(mass.centre, theirs.centre) > near {
            return Err(format!(
                "centre {:.4?} is not {:.4?}",
                mass.centre, theirs.centre
            ));
        }
        // a box is as good as what is at its sides says: on a spline or a
        // torus it may be well over the shape. So it refuses nothing by
        // itself, but where it is another, the surfaces that are told apart
        // only all together are looked at point by point
        let boxed = [(mass.low, theirs.low), (mass.high, theirs.high)]
            .iter()
            .all(|(a, b)| dist(*a, *b) <= 10.0 * near);
        if solid {
            let turned = skin * size * size;
            for (a, b) in mass.inertia.iter().zip(&theirs.inertia) {
                if (a - b).abs() > turned {
                    return off("inertia", *a, *b);
                }
            }
        }
        let faces = [ours, &self.shape].map(faces_of);
        // the faces to look at point by point: those no surface of the other's
        // answers for, or all of them
        let looked = match self.carried.get_or_init(|| carriers(faces[1].clone())) {
            Some(theirs) => {
                carriers(faces[0].clone()).map(|ours| unlike(&ours, theirs, size, !boxed))
            }
            None => None,
        };
        let looked = looked.as_ref().unwrap_or(&faces);
        for (from, to) in [(&looked[0], &faces[1]), (&looked[1], &faces[0])] {
            if from.is_empty() {
                continue;
            }
            let skin = |f: &[Shape]| Shape::compound(f).map_err(|e| e.to_string());
            let points = skin(from)?.sample(3, 4).map_err(|e| e.to_string())?;
            // enough of them, spread over all of it
            let every = points.len().div_ceil(MOST_POINTS).max(1);
            let points: Vec<_> = points.into_iter().step_by(every).collect();
            // a search of the whole skin takes as long as it has faces, so only
            // for what no face about the point answers for
            let points = none_near(points, to, near);
            if points.is_empty() {
                continue;
            }
            let far = skin(to)?
                .distances_of(&points)
                .map_err(|e| e.to_string())?
                .into_iter()
                .fold(0.0, f64::max);
            if far > near {
                return Err(format!(
                    "{} faces, not {}, one of them {far:.4} mm off",
                    ours.count(Kind::Face),
                    self.shape.count(Kind::Face)
                ));
            }
        }
        Ok(())
    }

    /// Element `index` of this shape on `ours`, a body each: the one body and
    /// element that is it, by where it lies and how large it is; none where
    /// nothing is, or more than one could be.
    pub fn find(&self, kind: Kind, index: u32, ours: &[&BodyIndex]) -> Option<(usize, u32)> {
        let sig = self.index().sig(kind, index)?;
        let mut found = ours
            .iter()
            .enumerate()
            .filter_map(|(i, b)| Some((i, find(&sig, b, &self.index().sig).ok()?.0)));
        let one = found.next()?;
        found.next().is_none().then_some(one)
    }
}
