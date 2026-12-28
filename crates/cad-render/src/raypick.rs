//! Picking faces, edges and vertices of solids under the cursor, on the
//! CPU from the meshes already in the scene (the ID-texture readback is not
//! built), on every mouse move. Vertices win within a few pixels, then
//! edges, then the nearest face; edges and vertices behind a face do not
//! pick. A ray meets only the runs of triangles whose boxes it passes
//! through (`RayIndex`), and points project through one matrix a pick
//! (`Camera::projector`): a part of 500 000 triangles took 9 ms a pointer
//! move testing every one.

use crate::camera::Camera;
use crate::pick::{PickId, PickKind};
use crate::scene::{MeshData, RenderObject, Scene};
use glam::{DMat4, DVec3, Vec3};
use std::sync::{Arc, Mutex};

/// Triangles a box: few enough that a ray tests few beyond those it
/// meets, many enough that the boxes are few to test.
const RUN: usize = 64;
/// Boxes a box over them: a sub-assembly of forty million triangles is over
/// half a million runs, whose boxes alone took a ray 50 ms.
const FAN: usize = 16;

/// Boxes round runs of a mesh's triangles, in the mesh's own space, made
/// the first time a ray is cast at it and kept with it (cloned with it,
/// cheaply). Made again when its counts change; a mesh is made whole, not
/// moved point by point, so the counts tell when it is another.
#[derive(Default)]
pub struct RayIndex(Mutex<Option<Arc<Runs>>>);

impl Clone for RayIndex {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.0.lock().map(|r| r.clone()).unwrap_or(None)))
    }
}

/// Not part of what a mesh is: meshes equal whatever their index holds.
impl PartialEq for RayIndex {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for RayIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RayIndex")
    }
}

/// A mesh's runs of triangles and of edge segments, and the counts they
/// were made from.
pub struct Runs {
    positions: usize,
    indices: usize,
    segments: usize,
    pub(crate) runs: Vec<Run>,
    pub(crate) edge_runs: Vec<Run>,
    /// The boxes over the runs, and over the edges': see [`tops`].
    run_tops: Vec<Vec<Run>>,
    edge_tops: Vec<Vec<Run>>,
    /// The mesh's distinct pick ids in order, once asked for
    /// (`RayIndex::ids`).
    ids: std::sync::OnceLock<Vec<u32>>,
    /// An even share of its triangles' corners, once asked for
    /// (`RayIndex::samples`).
    samples: std::sync::OnceLock<Vec<[f32; 3]>>,
}

/// Triangles (or edge segments) `first..first + count` and their box, a
/// hair wider than it (f32 points, f64 rays).
pub(crate) struct Run {
    pub(crate) first: usize,
    pub(crate) count: usize,
    pub(crate) min: DVec3,
    pub(crate) max: DVec3,
}

impl RayIndex {
    /// `mesh`'s runs, made now if they are not, or not for these counts.
    pub(crate) fn runs(&self, mesh: &MeshData) -> Arc<Runs> {
        let fresh = |r: &Arc<Runs>| {
            r.positions == mesh.positions.len()
                && r.indices == mesh.indices.len()
                && r.segments == mesh.edges.segments.len()
        };
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = kept.as_ref().filter(|r| fresh(r)) {
            return r.clone();
        }
        let made = Arc::new(Runs::of(mesh));
        *kept = Some(made.clone());
        made
    }

    /// What `mesh`, `whole` with only `tris` of its triangles and `segments`
    /// of its edges, casts rays at: `whole`'s boxes, those cut into made
    /// again.
    pub(crate) fn kept(
        &self,
        whole: &MeshData,
        mesh: &MeshData,
        tris: &[std::ops::Range<usize>],
        segments: &[std::ops::Range<usize>],
    ) -> Self {
        let of = self.runs(whole);
        let runs = Run::kept(&of.runs, tris, |t, b| tri_box(mesh, t, b));
        let edge_runs = Run::kept(&of.edge_runs, segments, |e, b| segment_box(mesh, e, b));
        Self(Mutex::new(Some(Arc::new(Runs::from_runs(
            mesh, runs, edge_runs,
        )))))
    }

    /// The box round what `mesh` draws, exactly, only the runs that may reach
    /// past what is boxed so far read; none when it draws nothing.
    pub(crate) fn drawn_bbox(&self, mesh: &MeshData) -> Option<[[f32; 3]; 2]> {
        let of = self.runs(mesh);
        let mut b = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        let past = |r: &Run, b: &(DVec3, DVec3)| r.min.cmplt(b.0).any() || r.max.cmpgt(b.1).any();
        for r in &of.runs {
            if past(r, &b) {
                (r.first..r.first + r.count).for_each(|t| tri_box(mesh, t, &mut b));
            }
        }
        for r in &of.edge_runs {
            if past(r, &b) {
                (r.first..r.first + r.count).for_each(|e| segment_box(mesh, e, &mut b));
            }
        }
        for (p, _) in &mesh.vertices {
            grow(&mut b, *p);
        }
        (b.0.x <= b.1.x).then(|| [b.0.as_vec3().to_array(), b.1.as_vec3().to_array()])
    }

    /// `use_` given `mesh`'s distinct pick ids, in order: what lights a whole
    /// component, every frame it is selected or pointed at. Every corner's
    /// was read each time, 100 ms a frame for a sub-assembly of twenty
    /// million triangles.
    pub fn ids<R>(&self, mesh: &MeshData, use_: impl FnOnce(&[u32]) -> R) -> R {
        let runs = self.runs(mesh);
        use_(runs.ids.get_or_init(|| {
            // a face's corners come together: one id a run of them is kept
            // before sorting
            let mut ids: Vec<u32> = vec![];
            for id in &mesh.pick_ids {
                if ids.last() != Some(id) {
                    ids.push(*id);
                }
            }
            ids.sort_unstable();
            ids.dedup();
            ids
        }))
    }

    /// `use_` given at most `most` corners of `mesh`'s triangles, an even
    /// share of them, kept with the boxes: they lie all over its points, over
    /// a gigabyte of them for a sub-assembly of twenty million triangles,
    /// which took a fit after a pause most of a second to read back. `most` is the same every time.
    pub(crate) fn samples<R>(
        &self,
        mesh: &MeshData,
        most: usize,
        use_: impl FnOnce(&[[f32; 3]]) -> R,
    ) -> R {
        let runs = self.runs(mesh);
        use_(runs.samples.get_or_init(|| {
            let step = mesh.indices.len().div_ceil(most).max(1);
            mesh.indices
                .iter()
                .step_by(step)
                .filter_map(|&i| mesh.positions.get(i as usize).copied())
                .collect()
        }))
    }
}

#[cfg(test)]
impl RayIndex {
    /// One run of all: every triangle and segment tested, in order, as
    /// before there was an index (the reference the runs are held to).
    fn whole(mesh: &MeshData) -> Self {
        let everything = |count| Run {
            first: 0,
            count,
            min: DVec3::splat(-1e9),
            max: DVec3::splat(1e9),
        };
        let runs = Runs {
            positions: mesh.positions.len(),
            indices: mesh.indices.len(),
            segments: mesh.edges.segments.len(),
            runs: vec![everything(mesh.indices.len() / 3)],
            edge_runs: vec![everything(mesh.edges.segments.len())],
            run_tops: vec![],
            edge_tops: vec![],
            ids: Default::default(),
            samples: Default::default(),
        };
        Self(Mutex::new(Some(Arc::new(runs))))
    }
}

impl Runs {
    fn of(mesh: &MeshData) -> Self {
        let runs = Run::all(mesh.indices.len() / 3, |t, b| tri_box(mesh, t, b));
        let edge_runs = Run::all(mesh.edges.segments.len(), |e, b| segment_box(mesh, e, b));
        Self::from_runs(mesh, runs, edge_runs)
    }

    fn from_runs(mesh: &MeshData, runs: Vec<Run>, edge_runs: Vec<Run>) -> Self {
        Self {
            positions: mesh.positions.len(),
            indices: mesh.indices.len(),
            segments: mesh.edges.segments.len(),
            run_tops: tops(&runs),
            edge_tops: tops(&edge_runs),
            runs,
            edge_runs,
            ids: Default::default(),
            samples: Default::default(),
        }
    }

    /// The next run of triangles from `at` that `missed` does not rule out,
    /// in order. A box over runs it rules out rules them all out: it must
    /// say so of a box only where it would of every box inside it.
    fn next(&self, at: &mut usize, missed: impl Fn(&Run) -> bool) -> Option<&Run> {
        next_of(&self.runs, &self.run_tops, at, missed)
    }

    /// The runs of edge segments `missed` does not rule out, in order, as
    /// [`Self::next`].
    fn edges_near<'a>(
        &'a self,
        missed: impl Fn(&Run) -> bool + 'a,
    ) -> impl Iterator<Item = &'a Run> + 'a {
        let mut at = 0;
        std::iter::from_fn(move || next_of(&self.edge_runs, &self.edge_tops, &mut at, &missed))
    }
}

/// Boxes over `runs`: one over each `FAN` of them, one over each `FAN` of
/// those, and so on to few. Runs that follow one another are of one face or
/// one body, so a box over them is about as tight as it could be.
fn tops(runs: &[Run]) -> Vec<Vec<Run>> {
    let over = |under: &[Run]| -> Vec<Run> {
        under
            .chunks(FAN)
            .map(|c| Run {
                first: c[0].first,
                count: c.iter().map(|r| r.count).sum(),
                min: c.iter().fold(DVec3::MAX, |m, r| m.min(r.min)),
                max: c.iter().fold(DVec3::MIN, |m, r| m.max(r.max)),
            })
            .collect()
    };
    let mut out: Vec<Vec<Run>> = vec![];
    loop {
        let under = out.last().map_or(runs, |l| l.as_slice());
        if under.len() <= FAN {
            return out;
        }
        let next = over(under);
        out.push(next);
    }
}

fn next_of<'a>(
    runs: &'a [Run],
    tops: &[Vec<Run>],
    at: &mut usize,
    missed: impl Fn(&Run) -> bool,
) -> Option<&'a Run> {
    'on: while *at < runs.len() {
        // the widest first
        let mut span = FAN.pow(tops.len() as u32);
        for level in tops.iter().rev() {
            if at.is_multiple_of(span) && missed(&level[*at / span]) {
                *at += span;
                continue 'on;
            }
            span /= FAN;
        }
        let run = &runs[*at];
        *at += 1;
        if !missed(run) {
            return Some(run);
        }
    }
    None
}

fn grow(b: &mut (DVec3, DVec3), p: [f32; 3]) {
    let p = DVec3::from(Vec3::from(p));
    *b = (b.0.min(p), b.1.max(p));
}

/// `b` grown round triangle `t` of `mesh`.
fn tri_box(mesh: &MeshData, t: usize, b: &mut (DVec3, DVec3)) {
    for i in &mesh.indices[t * 3..t * 3 + 3] {
        if let Some(p) = mesh.positions.get(*i as usize) {
            grow(b, *p);
        }
    }
}

/// `b` grown round edge segment `e` of `mesh`.
fn segment_box(mesh: &MeshData, e: usize, b: &mut (DVec3, DVec3)) {
    for p in mesh.edges.segments[e] {
        grow(b, p);
    }
}

impl Run {
    /// `count` things from `first`, boxed round the points `of` puts in the
    /// box it is given.
    fn round(first: usize, count: usize, of: &impl Fn(usize, &mut (DVec3, DVec3))) -> Run {
        let mut b = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        for i in first..first + count {
            of(i, &mut b);
        }
        let (min, max) = b;
        let pad = 1e-6 * (1.0 + (max - min).max_element().abs().min(1e12));
        Run {
            first,
            count,
            min: min - DVec3::splat(pad),
            max: max + DVec3::splat(pad),
        }
    }

    /// `runs`, made by [`Self::all`], of only the things `kept` lists, which
    /// are numbered on once the rest are gone; `of` as they are then.
    fn kept(
        runs: &[Run],
        kept: &[std::ops::Range<usize>],
        of: impl Fn(usize, &mut (DVec3, DVec3)),
    ) -> Vec<Run> {
        let mut out = Vec::with_capacity(runs.len());
        let mut now = 0;
        for r in kept {
            let mut at = r.start;
            while let Some(run) = runs.get(at / RUN).filter(|_| at < r.end) {
                let end = (run.first + run.count).min(r.end);
                let count = end - at;
                out.push(if count == run.count {
                    Run {
                        first: now,
                        count,
                        min: run.min,
                        max: run.max,
                    }
                } else {
                    Run::round(now, count, &of)
                });
                (at, now) = (end, now + count);
            }
        }
        out
    }

    /// `n` things in runs of `RUN`, each boxed round the points `of` puts
    /// in the box it is given (min, max).
    fn all(n: usize, of: impl Fn(usize, &mut (DVec3, DVec3))) -> Vec<Run> {
        let mut runs = Vec::with_capacity(n.div_ceil(RUN));
        let mut first = 0;
        while first < n {
            let count = RUN.min(n - first);
            runs.push(Run::round(first, count, &of));
            first += count;
        }
        runs
    }

    /// Whether what is in the box may show within `px_radius` of the pixel
    /// `(px, py)`: its corners' screen box, so widened, holds it (the box
    /// on screen holds all it holds, when all of it is in front of the
    /// camera; when not, it may).
    fn near_on_screen(
        &self,
        place: &impl Fn([f32; 3]) -> DVec3,
        view: &crate::camera::Projector,
        (px, py): (f64, f64),
        px_radius: f64,
    ) -> bool {
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for k in 0..8 {
            let pick = |axis: usize| {
                if k >> axis & 1 == 0 {
                    self.min[axis]
                } else {
                    self.max[axis]
                }
            };
            let corner = [pick(0) as f32, pick(1) as f32, pick(2) as f32];
            let Some((x, y)) = view.project(place(corner)) else {
                return true;
            };
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        px >= lo.0 - px_radius
            && px <= hi.0 + px_radius
            && py >= lo.1 - px_radius
            && py <= hi.1 + px_radius
    }

    /// Where along the ray `o + t d` it enters the box, if it meets it.
    fn entry(&self, o: DVec3, d: DVec3) -> Option<f64> {
        let (mut near, mut far) = (f64::MIN, f64::MAX);
        for k in 0..3 {
            if d[k].abs() < 1e-300 {
                if o[k] < self.min[k] || o[k] > self.max[k] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((self.min[k] - o[k]) / d[k], (self.max[k] - o[k]) / d[k]);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return None;
            }
        }
        (far > 0.0).then_some(near)
    }
}

/// The ray `o + t d` in an object's own space, the same `t` along it.
fn local_ray(obj: &RenderObject, o: DVec3, d: DVec3) -> (DVec3, DVec3) {
    let m = glam::Mat4::from_cols_array_2d(&obj.transform).as_dmat4();
    if m == DMat4::IDENTITY {
        return (o, d);
    }
    let inv = m.inverse();
    (inv.transform_point3(o), inv.transform_vector3(d))
}

/// Where an object's mesh point is in the world: its transform applied (a
/// component placed in an assembly; identity for a part's bodies).
pub(crate) fn placer(obj: &RenderObject) -> impl Fn([f32; 3]) -> DVec3 + use<> {
    let m = glam::Mat4::from_cols_array_2d(&obj.transform).as_dmat4();
    let identity = m == DMat4::IDENTITY;
    move |p: [f32; 3]| {
        let p = DVec3::from(Vec3::from(p));
        if identity { p } else { m.transform_point3(p) }
    }
}

/// Whether clicks can land on `obj`: drawn or there only to be clicked
/// (`pick_only`), and not see-through (`see_through`: clicks go through
/// it).
fn takes_clicks(obj: &RenderObject) -> bool {
    (obj.visible || obj.pick_only) && !obj.see_through
}

/// Pick radii, logical pixels.
pub const VERTEX_PX: f64 = 8.0;
pub const EDGE_PX: f64 = 6.0;

/// Two picks this close on screen, in pixels, are as near as each other:
/// the one nearer the eye is taken.
const TIE_PX: f64 = 0.25;

/// How far apart along the ray, mm, a section's cut and a face still meet
/// it at one place, the cut winning the pick: a face lying on the cut's
/// plane meets the ray where the cut does, give or take the meshes' single
/// precision, which grows with how far from the origin the point is (a
/// metre out, a few ten-thousandths of a millimetre).
fn cut_tie(at: DVec3) -> f64 {
    (at.abs().max_element() * 1e-6).max(1e-3)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub id: PickId,
    /// Distance along the cursor ray, for comparing with other things
    /// under the cursor (datum planes).
    pub depth: f64,
}

/// What a solid shows under the pixel `(px, py)` of a `w` x `h` view.
pub fn pick(scene: &Scene, camera: &Camera, px: f64, py: f64, w: f64, h: f64) -> Option<Hit> {
    pick_among(scene, camera, px, py, w, h, &|_| true)
}

/// [`pick`] among the faces, edges and vertices `takes` takes, the others
/// neither picked nor hiding anything: what a tool builds, which an edge
/// behind it must still pick through (a Velar fill spans the seams still
/// to pick, and took their clicks).
pub fn pick_among(
    scene: &Scene,
    camera: &Camera,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
    takes: &dyn Fn(&PickId) -> bool,
) -> Option<Hit> {
    let (o, d) = camera.ray(px, py, w, h);
    let (face, front) = nearest_where(scene, o, d, &|id| id.kind == PickKind::Face && takes(id))
        .unwrap_or((None, f64::MAX));
    // A little behind the face, so its own edges are not hidden by it: a
    // pixel's worth of world units. Not a share of the depth, which is
    // measured from the far-away ray origin of an orthographic camera and
    // let edges just behind a face pick through it.
    let slack = 2.0 * camera.units_per_pixel(h);
    let limit = front + slack;
    let view = camera.projector(w, h);
    // `clip`: what the section cuts away is not met, but for its own cut
    // faces, which lie on its plane
    let near = |p: [f32; 3], clip: bool| -> Option<(f64, f64)> {
        let p = DVec3::from(Vec3::from(p));
        if clip && scene.section.is_some_and(|s| s.cuts(p)) {
            return None;
        }
        let (sx, sy) = view.project(p)?;
        Some(((sx - px).hypot(sy - py), (p - o).dot(d)))
    };

    // an edge or a vertex a few pixels off is taken over the face under the
    // pointer where it is seen: judged against the face in
    // front of it, not the one under the pointer, which beside a face seen
    // at a slant is nearer than the edge and refused it a pixel out
    let faces = |id: &PickId| id.kind == PickKind::Face && takes(id);
    let seen =
        |depth: f64, at: DVec3| depth <= limit || seen_at(scene, camera, w, h, at, slack, &faces);
    // of two as near on screen, the one nearer the eye: face on, a section's
    // cut and the edge of the part behind it are one line
    let nearer = |dist: f64, depth: f64, best: &Option<(f64, Hit)>| {
        best.as_ref().is_none_or(|(b, h)| {
            dist < b - TIE_PX || (dist <= b + TIE_PX && depth < h.depth - 1e-9)
        })
    };
    let mut best_vertex: Option<(f64, Hit)> = None;
    let mut best_edge: Option<(f64, Hit)> = None;
    for obj in scene.objects.iter().filter(|o| takes_clicks(o)) {
        let place = placer(obj);
        let clip = !obj.uncut;
        let near = |p: [f32; 3]| near(place(p).as_vec3().to_array(), clip);
        for (p, id) in &obj.mesh.vertices {
            if let Some((dist, depth)) = near(*p)
                && dist <= VERTEX_PX
                && nearer(dist, depth, &best_vertex)
                && let Some(id) = obj.pick(*id).filter(|id| takes(id))
                && seen(depth, place(*p))
            {
                best_vertex = Some((dist, Hit { id, depth }));
            }
        }
        let edges = &obj.mesh.edges;
        let index = obj.mesh.ray_index.runs(&obj.mesh);
        let near_runs = index.edges_near(|r| !r.near_on_screen(&place, &view, (px, py), EDGE_PX));
        for i in near_runs.flat_map(|r| r.first..r.first + r.count) {
            let [a, b] = &edges.segments[i];
            let Some(id) = edges
                .pick_ids
                .get(i)
                .and_then(|id| obj.pick(*id))
                .filter(|id| takes(id))
            else {
                continue;
            };
            let (pa, pb) = (place(*a), place(*b));
            let (Some(sa), Some(sb)) = (view.project(pa), view.project(pb)) else {
                continue;
            };
            let (dist, u) = segment_distance((px, py), sa, sb);
            if dist > EDGE_PX || best_edge.as_ref().is_some_and(|(b, _)| dist > b + TIE_PX) {
                continue;
            }
            if clip && scene.section.is_some_and(|s| s.cuts(pa.lerp(pb, u))) {
                continue;
            }
            let at = pa.lerp(pb, u);
            let depth = (at - o).dot(d);
            if nearer(dist, depth, &best_edge)
                && seen(depth, at)
                && !behind_at(scene, camera, w, h, obj, i, at, takes)
            {
                best_edge = Some((dist, Hit { id, depth }));
            }
        }
    }
    best_vertex.or(best_edge).map(|(_, h)| h).or(face)
}

/// Whether the point `at` is seen: no face `faces` takes lies in front of it,
/// along the camera's ray through it, by more than `slack` (an edge's or a
/// vertex's own point, as a face beside it hides it or not).
#[allow(clippy::too_many_arguments)]
fn seen_at(
    scene: &Scene,
    camera: &Camera,
    w: f64,
    h: f64,
    at: DVec3,
    slack: f64,
    faces: &dyn Fn(&PickId) -> bool,
) -> bool {
    let Some((sx, sy)) = camera.projector(w, h).project(at) else {
        return false;
    };
    let (o, d) = camera.ray(sx, sy, w, h);
    let along = (at - o).dot(d);
    nearest_where(scene, o, d, faces).is_none_or(|(_, t)| t >= along - slack)
}

/// Whether the `i`th edge segment of `obj` is hidden at `at`, a point of
/// it, as the view hides it (`hidden_at_centre` in `scene.wgsl`): a face
/// that `takes` takes lies in front of it, along the camera's ray through
/// it, by more than its body's meshes can disagree (`LineSet::pulls`),
/// square to that face. An edge with none, or in a scene showing an extension's surfaces, is
/// hidden only as the depth test hides it (each pick's own `limit`).
#[allow(clippy::too_many_arguments)]
fn behind_at(
    scene: &Scene,
    camera: &Camera,
    w: f64,
    h: f64,
    obj: &RenderObject,
    i: usize,
    at: DVec3,
    takes: &dyn Fn(&PickId) -> bool,
) -> bool {
    let Some(&pull) = obj.mesh.edges.pulls.get(i) else {
        return false;
    };
    if pull < 0.0 || !scene.data.is_empty() || obj.mesh.indices.is_empty() {
        return false;
    }
    let Some((sx, sy)) = camera.projector(w, h).project(at) else {
        return false;
    };
    let (o, d) = camera.ray(sx, sy, w, h);
    let along = (at - o).dot(d);
    // the meshes' points are single precision
    let rounding = 1e-6 * (at.length() + 1.0);
    nearest_facing(scene, o, d, &|id| id.kind == PickKind::Face && takes(id))
        .is_some_and(|(_, t, facing)| (along - t - rounding) * facing > f64::from(pull))
}

/// The edge of the object in `slot` nearest the cursor, if no face of any
/// object hides it: what a fillet tool picks from the edges of the shape it
/// builds on, drawn over its preview.
pub fn pick_edge_of(
    scene: &Scene,
    slot: u16,
    camera: &Camera,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
) -> Option<Hit> {
    pick_edge_hidden_by(scene, slot, camera, px, py, w, h, &|_| true)
}

/// [`pick_edge_of`], hidden only by the faces `hides` takes: a fill's
/// edges are picked from the part as it was, drawn over the fill being
/// built, which spans the edges still to pick and must not hide them.
#[allow(clippy::too_many_arguments)]
pub fn pick_edge_hidden_by(
    scene: &Scene,
    slot: u16,
    camera: &Camera,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
    hides: &dyn Fn(&PickId) -> bool,
) -> Option<Hit> {
    pick_edge_among_hidden_by(scene, &[slot], camera, px, py, w, h, hides)
}

/// [`pick_edge_hidden_by`] among the edges of the objects in `slots`, the
/// nearest on screen: a fill's or a boundary's curves, picked on the part
/// as it was and on the 3D curves no body holds.
#[allow(clippy::too_many_arguments)]
pub fn pick_edge_among_hidden_by(
    scene: &Scene,
    slots: &[u16],
    camera: &Camera,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
    hides: &dyn Fn(&PickId) -> bool,
) -> Option<Hit> {
    let (o, d) = camera.ray(px, py, w, h);
    let slack = 2.0 * camera.units_per_pixel(h);
    let faces = |id: &PickId| id.kind == PickKind::Face && hides(id);
    let limit = nearest_where(scene, o, d, &faces).map_or(f64::MAX, |(_, t)| t + slack);
    let view = camera.projector(w, h);
    let mut best: Option<(f64, Hit)> = None;
    for obj in scene
        .objects
        .iter()
        .filter(|o| o.visible && !o.see_through && slots.contains(&o.slot))
    {
        let place = placer(obj);
        let edges = &obj.mesh.edges;
        let index = obj.mesh.ray_index.runs(&obj.mesh);
        let near_runs = index.edges_near(|r| !r.near_on_screen(&place, &view, (px, py), EDGE_PX));
        for i in near_runs.flat_map(|r| r.first..r.first + r.count) {
            let [a, b] = &edges.segments[i];
            let Some(id) = edges.pick_ids.get(i).and_then(|id| obj.pick(*id)) else {
                continue;
            };
            let (pa, pb) = (place(*a), place(*b));
            let (Some(sa), Some(sb)) = (view.project(pa), view.project(pb)) else {
                continue;
            };
            let (dist, u) = segment_distance((px, py), sa, sb);
            if dist > EDGE_PX || best.is_some_and(|(b, _)| dist >= b) {
                continue;
            }
            if !obj.uncut && scene.section.is_some_and(|s| s.cuts(pa.lerp(pb, u))) {
                continue;
            }
            let at = pa.lerp(pb, u);
            let depth = (at - o).dot(d);
            let face_hides = |id: &PickId| hides(id);
            // seen where it is, as `pick_among` judges it
            if (depth <= limit || seen_at(scene, camera, w, h, at, slack, &faces))
                && !behind_at(scene, camera, w, h, obj, i, at, &face_hides)
            {
                best = Some((dist, Hit { id, depth }));
            }
        }
    }
    best.map(|(_, h)| h)
}

/// The vertex of the object in `slot` nearest the cursor, within
/// [`VERTEX_PX`], hidden only by the faces `hides` takes, as
/// [`pick_edge_hidden_by`]: a fill's guide points, picked on the part as
/// it was under the fill being built.
#[allow(clippy::too_many_arguments)]
pub fn pick_vertex_hidden_by(
    scene: &Scene,
    slot: u16,
    camera: &Camera,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
    hides: &dyn Fn(&PickId) -> bool,
) -> Option<Hit> {
    let (o, d) = camera.ray(px, py, w, h);
    let slack = 2.0 * camera.units_per_pixel(h);
    let faces = |id: &PickId| id.kind == PickKind::Face && hides(id);
    let limit = nearest_where(scene, o, d, &faces).map_or(f64::MAX, |(_, t)| t + slack);
    let obj = scene
        .objects
        .iter()
        .find(|o| o.slot == slot && o.visible && !o.see_through)?;
    let place = placer(obj);
    let view = camera.projector(w, h);
    let mut best: Option<(f64, Hit)> = None;
    for (p, id) in &obj.mesh.vertices {
        let p = place(*p);
        if !obj.uncut && scene.section.is_some_and(|s| s.cuts(p)) {
            continue;
        }
        let Some((sx, sy)) = view.project(p) else {
            continue;
        };
        let dist = (sx - px).hypot(sy - py);
        let depth = (p - o).dot(d);
        if dist <= VERTEX_PX
            && best.is_none_or(|(b, _)| dist < b)
            && let Some(id) = obj.pick(*id)
            && (depth <= limit || seen_at(scene, camera, w, h, p, slack, &faces))
        {
            best = Some((dist, Hit { id, depth }));
        }
    }
    best.map(|(_, h)| h)
}

/// The face under the cursor, ignoring edges and vertices beside it: for
/// picking faces only (where a sketch goes).
pub fn pick_face(scene: &Scene, camera: &Camera, px: f64, py: f64, w: f64, h: f64) -> Option<Hit> {
    let (o, d) = camera.ray(px, py, w, h);
    nearest_face(scene, o, d)
}

/// Whether a solid's face is in front of the world point `p`, which shows
/// at pixel `(px, py)`: for markers drawn over the view (the origin dot)
/// that must not show through parts.
pub fn hides(scene: &Scene, camera: &Camera, p: DVec3, px: f64, py: f64, w: f64, h: f64) -> bool {
    hides_by(scene, camera, p, px, py, w, h, &|_| true)
}

/// [`hides`], by the faces `hiding` takes only: what a running tool
/// builds, see-through over the part, hides nothing it picks.
#[allow(clippy::too_many_arguments)]
pub fn hides_by(
    scene: &Scene,
    camera: &Camera,
    p: DVec3,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
    hiding: &dyn Fn(&PickId) -> bool,
) -> bool {
    let (o, d) = camera.ray(px, py, w, h);
    let along = (p - o).dot(d);
    let slack = 2.0 * camera.units_per_pixel(h);
    nearest_where(scene, o, d, &|id| id.kind == PickKind::Face && hiding(id))
        .is_some_and(|(_, t)| t < along - slack)
}

fn nearest_face(scene: &Scene, o: DVec3, d: DVec3) -> Option<Hit> {
    nearest(scene, o, d).and_then(|(hit, _)| hit)
}

/// What is under the cursor when a whole object picks as one (a body of
/// an extension's tab, `Scene::upsert_body`): the nearest triangle's id,
/// whatever its kind.
pub fn pick_object(
    scene: &Scene,
    camera: &Camera,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
) -> Option<Hit> {
    let (o, d) = camera.ray(px, py, w, h);
    nearest_where(scene, o, d, &|_| true).and_then(|(hit, _)| hit)
}

/// What the ray meets first and how far along: a face to pick, or a
/// section view's cut face (a solid's inside seen through the cut), which hides what is behind it but is nothing to pick.
/// What a section cuts away is not met.
fn nearest(scene: &Scene, o: DVec3, d: DVec3) -> Option<(Option<Hit>, f64)> {
    nearest_where(scene, o, d, &|id| id.kind == PickKind::Face)
}

/// The slot of the object a ray from `o` along `d` meets first, among those
/// `takes` takes: what stands in the way of something moved that way
/// (Auto Explode).
pub fn first_face(scene: &Scene, o: DVec3, d: DVec3, takes: &dyn Fn(u16) -> bool) -> Option<u16> {
    let (hit, _) = nearest_where(scene, o, d, &|id| {
        id.kind == PickKind::Face && takes(id.slot)
    })?;
    hit.map(|h| h.id.slot)
}

/// `nearest`, meeting the triangles whose pick id `takes` accepts.
fn nearest_where(
    scene: &Scene,
    o: DVec3,
    d: DVec3,
    takes: &dyn Fn(&PickId) -> bool,
) -> Option<(Option<Hit>, f64)> {
    nearest_facing(scene, o, d, takes).map(|(hit, t, _)| (hit, t))
}

/// [`nearest_where`], with how squarely the ray meets what it meets: 1
/// square on, towards 0 aslant.
fn nearest_facing(
    scene: &Scene,
    o: DVec3,
    d: DVec3,
    takes: &dyn Fn(&PickId) -> bool,
) -> Option<(Option<Hit>, f64, f64)> {
    let mut best: Option<(Option<Hit>, f64)> = None;
    let mut facing = 1.0;
    // whether `best` is a section's cut: it keeps a pick a face on its
    // plane ties with, whichever comes first
    let mut best_cut = false;
    // under a section, each solid's (object, group) nearest kept triangle
    // the ray meets, and whether that one is turned away: the ray came
    // into the solid through the cut when it is
    let mut entered: Vec<((usize, usize), f64, bool)> = vec![];
    let takes_clicks = scene.objects.iter().enumerate();
    for (oi, obj) in takes_clicks.filter(|(_, o)| self::takes_clicks(o)) {
        let m = &obj.mesh;
        let place = placer(obj);
        let (lo, ld) = local_ray(obj, o, d);
        let index = m.ray_index.runs(m);
        // only the runs whose boxes the ray meets before what it has met:
        // every triangle of the others is missed, or met farther
        let mut at = 0;
        // (a cut's flat box met where a face on its plane was: its triangles
        // may still win the tie. Its few runs are asked one by one, as the
        // tie is not one distance for a box and those inside it)
        while let Some(run) = index.next(&mut at, |run| {
            run.entry(lo, ld)
                .is_none_or(|near| !obj.uncut && best.is_some_and(|(_, bt)| near >= bt))
        }) {
            if obj.uncut
                && run.entry(lo, ld).is_none_or(|near| {
                    best.is_some_and(|(_, bt)| near >= bt + cut_tie(o + d * near))
                })
            {
                continue;
            }
            for tri in m.indices[run.first * 3..(run.first + run.count) * 3].chunks_exact(3) {
                let p = |i: u32| place(m.positions[i as usize]);
                let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
                let Some(t) = ray_triangle(o, d, a, b, c) else {
                    continue;
                };
                let mut away = false;
                // a section's own cut faces lie on its plane
                if let Some(s) = scene.section.filter(|_| !obj.uncut) {
                    if s.cuts(o + d * t) {
                        continue;
                    }
                    // turned away (meshes are wound outward), of a solid:
                    // its inside, seen through the cut, nothing to pick
                    let group = m.groups.get(tri[0] as usize).copied().unwrap_or(0) as usize;
                    if obj.group_solid.get(group).copied().unwrap_or(false) {
                        away = (b - a).cross(c - a).dot(d) > 0.0;
                        let key = (oi, group);
                        match entered.iter_mut().find(|(k, _, _)| *k == key) {
                            Some(rec) if t < rec.1 => {
                                rec.1 = t;
                                rec.2 = away;
                            }
                            Some(_) => {}
                            None => entered.push((key, t, away)),
                        }
                    }
                }
                // a section's cut wins over a face on its plane, as it is
                // drawn over it
                let tie = match (obj.uncut, best_cut) {
                    (true, _) => cut_tie(o + d * t),
                    (false, true) => -cut_tie(o + d * t),
                    (false, false) => 0.0,
                };
                if away || best.is_some_and(|(_, bt)| t >= bt + tie) {
                    continue;
                }
                let raw = m.pick_ids.get(tri[0] as usize).copied().unwrap_or(0);
                let id = obj.pick(raw).filter(|id| takes(id));
                let square = || (b - a).cross(c - a).normalize_or(d).dot(d).abs();
                if let Some(id) = id {
                    best = Some((Some(Hit { id, depth: t }), t));
                    best_cut = obj.uncut;
                    facing = square();
                } else if obj.uncut && obj.pick(raw).is_none() {
                    // a section's cut while it picks nothing (Measure
                    // closed): it hides what is behind it, as the view's
                    // own cut face does
                    best = Some((None, t));
                    best_cut = true;
                    facing = square();
                }
            }
        }
    }
    // the cut face: where the ray crosses the cut inside a solid, which
    // hides what is behind it and picks nothing. The ray is inside there
    // when the first kept triangle it meets of that solid is turned away;
    // a face met before that is the way in, and picks (it
    // was taken for the cut face and would not pick, nor hover)
    if let Some(s) = scene.section {
        let n = DVec3::from(s.normal);
        let along = n.dot(d);
        if along.abs() > 1e-12 {
            let crossing = n.dot(DVec3::from(s.origin) - o) / along;
            let nearest = best.map_or(f64::MAX, |(_, bt)| bt);
            let through_the_cut = entered
                .iter()
                .any(|(_, t, away)| *away && *t <= nearest && crossing > 0.0 && crossing < *t);
            if through_the_cut && crossing < nearest {
                best = Some((None, crossing));
                facing = along.abs();
            }
        }
    }
    best.map(|(hit, t)| (hit, t, facing))
}

/// A mesh's pick id told from its others whatever slot it says: the slot is
/// the object's that draws the mesh, not the mesh's (`RenderObject::id`).
fn element(id: u32) -> u32 {
    PickId::in_slot(id, 0)
}

/// A face's centre (area-weighted), its normal, and whether it is flat
/// (every triangle faces the same way). `face` is the encoded pick id, in
/// any slot.
pub fn face_frame(mesh: &MeshData, face: u32) -> Option<(DVec3, DVec3, bool)> {
    // one face, compared as it is read: a set asked of every triangle made
    // a tool started on a thousand faces of a big part slow
    let want = element(face);
    frames_where(mesh, |id| (element(id) == want).then_some(face)).remove(&face)
}

/// Each of `faces`' frames (`face_frame`), the mesh read once for them all:
/// a face at a time read it once a face, and a tool started on 300 bodies
/// selected whole held the window seconds.
pub fn face_frames(
    mesh: &MeshData,
    faces: &std::collections::HashSet<u32>,
) -> std::collections::HashMap<u32, (DVec3, DVec3, bool)> {
    let asked: std::collections::HashMap<u32, u32> =
        faces.iter().map(|face| (element(*face), *face)).collect();
    frames_where(mesh, |id| asked.get(&element(id)).copied())
}

/// The frames of the faces `asked` names: for a triangle's pick id, the
/// face it is asked as, if it is.
fn frames_where(
    mesh: &MeshData,
    asked: impl Fn(u32) -> Option<u32>,
) -> std::collections::HashMap<u32, (DVec3, DVec3, bool)> {
    type Tri = (DVec3, DVec3, DVec3);
    let mut each: std::collections::HashMap<u32, Vec<(Tri, DVec3)>> =
        std::collections::HashMap::new();
    for tri in mesh.indices.chunks_exact(3) {
        let Some(id) = mesh.pick_ids.get(tri[0] as usize) else {
            continue;
        };
        let Some(face) = asked(*id) else {
            continue;
        };
        let p = |i: u32| DVec3::from(Vec3::from(mesh.positions[i as usize]));
        let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
        let n = (b - a).cross(c - a);
        if n.length() * 0.5 < 1e-12 {
            continue;
        }
        each.entry(face).or_default().push(((a, b, c), n));
    }
    each.into_iter()
        .filter_map(|(face, tris)| Some((face, frame_of(&tris)?)))
        .collect()
}

/// A face's frame from its triangles, each with its normal unnormalised.
fn frame_of(tris: &[((DVec3, DVec3, DVec3), DVec3)]) -> Option<(DVec3, DVec3, bool)> {
    let mut area = 0.0;
    let mut centre = DVec3::ZERO;
    let mut normal = DVec3::ZERO;
    for &((a, b, c), n) in tris {
        let ar = n.length() * 0.5;
        area += ar;
        centre += (a + b + c) / 3.0 * ar;
        normal += n;
    }
    if area <= 0.0 {
        return None;
    }
    let normal = normal.normalize_or_zero();
    let centre = centre / area;
    // flat where every corner lies on the plane through the centre square
    // to the normal, as near as the mesh's f32 positions tell: a thin
    // triangle's own normal is no test, as on a tilted face their rounding
    // tips it by degrees, and a flat face was taken for a curved one
    let corners = || tris.iter().flat_map(|&((a, b, c), _)| [a, b, c]);
    let (lo, hi) = corners().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| {
        (lo.min(p), hi.max(p))
    });
    let reach = (hi - lo).length().max(lo.abs().max(hi.abs()).max_element());
    let near = 1e-5 * reach;
    // and it has one: right round a cylinder or a torus the triangles' cancel,
    // and every corner lies square to none (New Sketch took a
    // cylinder's side for a plane, turned the view nowhere and stopped the app)
    let flat = normal != DVec3::ZERO && corners().all(|p| (p - centre).dot(normal).abs() <= near);
    // A face with a hole has its centre in the hole: put the handle on
    // the face, at its point nearest the centre.
    let on_face = tris
        .iter()
        .map(|&((a, b, c), _)| closest_on_triangle(centre, a, b, c))
        .min_by(|p, q| {
            p.distance_squared(centre)
                .total_cmp(&q.distance_squared(centre))
        })
        .unwrap_or(centre);
    // Nudged in from the hole's rim so it reads as on the face.
    let inward = tris
        .iter()
        .map(|&((a, b, c), _)| (a + b + c) / 3.0)
        .min_by(|p, q| {
            p.distance_squared(on_face)
                .total_cmp(&q.distance_squared(on_face))
        })
        .unwrap_or(on_face);
    let at = if on_face.distance_squared(centre) < 1e-12 {
        centre
    } else {
        on_face + (inward - on_face) * 0.5
    };
    Some((at, normal, flat))
}

/// The line a curved face runs along, when it has one: a cylinder's axis,
/// or the direction any face swept along a line was swept in, square to
/// every one of its triangles' normals; and the face's middle by area (on
/// a whole cylinder's axis). `None` for a flat face and for one curved
/// every way (a sphere, a cone, a freeform face): Normal To looks along
/// it, or refuses. `face` is the encoded pick id.
pub fn face_axis(mesh: &MeshData, face: u32) -> Option<(DVec3, DVec3)> {
    let mut centre = DVec3::ZERO;
    let mut area = 0.0;
    let normals: Vec<DVec3> = mesh
        .indices
        .chunks_exact(3)
        .filter(|tri| {
            mesh.pick_ids
                .get(tri[0] as usize)
                .is_some_and(|id| element(*id) == element(face))
        })
        .filter_map(|tri| {
            let p = |i: u32| DVec3::from(Vec3::from(mesh.positions[i as usize]));
            let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
            let n = (b - a).cross(c - a);
            centre += (a + b + c) / 3.0 * n.length();
            area += n.length();
            n.try_normalize()
        })
        .collect();
    let centre = centre / area.max(1e-300);
    let first = *normals.first()?;
    // the normal most unlike the first: square to both, the axis
    let other = normals
        .iter()
        .max_by(|a, b| {
            first
                .cross(**a)
                .length_squared()
                .total_cmp(&first.cross(**b).length_squared())
        })
        .copied()?;
    let across = first.cross(other);
    if across.length() < 1e-3 {
        return None;
    }
    let axis = across.normalize();
    normals
        .iter()
        .all(|n| n.dot(axis).abs() < 1e-3)
        .then_some((axis, centre))
}

/// Which way is out of the solids on a plane: `Some(1.0)` when the faces
/// of visible solids lying in the plane through `origin` look along
/// `normal`, `Some(-1.0)` when they look against it (area decides when
/// both do), `None` when no face lies in it. A sketch on a face takes the
/// engine's placement, whose normal can point into the material; the
/// tessellation's triangles are wound outward, so they say which side to
/// look from.
pub fn outside_of(scene: &Scene, origin: DVec3, normal: DVec3) -> Option<f64> {
    let n = normal.try_normalize()?;
    let mut along = 0.0;
    for obj in scene.objects.iter().filter(|o| o.visible) {
        let m = &obj.mesh;
        let size = DVec3::from(Vec3::from(m.bbox[1])) - DVec3::from(Vec3::from(m.bbox[0]));
        // f32 positions: a share of the part's size, not an absolute.
        let tol = 1e-5 * (1.0 + size.length());
        for tri in m.indices.chunks_exact(3) {
            let p = |i: u32| DVec3::from(Vec3::from(m.positions[i as usize]));
            let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
            if [a, b, c].iter().any(|q| (*q - origin).dot(n).abs() > tol) {
                continue;
            }
            // Twice the area, signed by which way the triangle faces.
            along += (b - a).cross(c - a).dot(n);
        }
    }
    (along.abs() > 1e-12).then(|| along.signum())
}

/// A straight edge's direction (unit, as its polyline runs), `None` for a
/// curved one or one not in the mesh. `edge` is the encoded pick id.
pub fn edge_direction(mesh: &MeshData, edge: u32) -> Option<DVec3> {
    let mut along: Option<DVec3> = None;
    for ([a, b], _) in mesh
        .edges
        .segments
        .iter()
        .zip(&mesh.edges.pick_ids)
        .filter(|(_, id)| element(**id) == element(edge))
    {
        let Some(v) = (DVec3::from(Vec3::from(*b)) - DVec3::from(Vec3::from(*a))).try_normalize()
        else {
            continue;
        };
        match along {
            None => along = Some(v),
            // a curve's segments turn; a line's all run one way
            Some(d) if d.cross(v).length() > 1e-3 => return None,
            Some(_) => {}
        }
    }
    along
}

/// An edge's midpoint (along its polyline) and the direction out of the
/// material there: the bisector of the normals of the faces that meet at
/// it (a fillet handle drags along it). `edge` is the encoded pick id.
pub fn edge_frame(mesh: &MeshData, edge: u32) -> Option<(DVec3, DVec3)> {
    let segs: Vec<(DVec3, DVec3)> = mesh
        .edges
        .segments
        .iter()
        .zip(&mesh.edges.pick_ids)
        .filter(|(_, id)| element(**id) == element(edge))
        .map(|([a, b], _)| (DVec3::from(Vec3::from(*a)), DVec3::from(Vec3::from(*b))))
        .collect();
    let total: f64 = segs.iter().map(|(a, b)| a.distance(*b)).sum();
    if segs.is_empty() || total <= 0.0 {
        return None;
    }
    let mut left = total / 2.0;
    let mut mid = segs[0].0;
    for (a, b) in &segs {
        let len = a.distance(*b);
        if left <= len {
            mid = a.lerp(*b, left / len);
            break;
        }
        left -= len;
    }
    // Faces touching the midpoint: their triangle normals there.
    let tol = 1e-4 * (1.0 + total);
    let mut per_face: std::collections::HashMap<u32, (f64, DVec3)> = Default::default();
    for tri in mesh.indices.chunks_exact(3) {
        let Some(&face) = mesh.pick_ids.get(tri[0] as usize) else {
            continue;
        };
        let p = |i: u32| DVec3::from(Vec3::from(mesh.positions[i as usize]));
        let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
        let dist = mid.distance(closest_on_triangle(mid, a, b, c));
        let n = (b - a).cross(c - a).normalize_or_zero();
        let entry = per_face.entry(face).or_insert((f64::MAX, n));
        if dist < entry.0 {
            *entry = (dist, n);
        }
    }
    let sum: DVec3 = per_face
        .values()
        .filter(|(dist, _)| *dist <= tol)
        .map(|(_, n)| *n)
        .sum();
    let dir = sum.normalize_or_zero();
    let along = segs[0].1 - segs[0].0;
    let dir = if dir == DVec3::ZERO {
        along.any_orthonormal_vector()
    } else {
        dir
    };
    Some((mid, dir))
}

/// The point of triangle `a b c` closest to `p` (Ericson, Real-Time
/// Collision Detection, 5.1.5).
fn closest_on_triangle(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> DVec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// Möller-Trumbore: distance along the ray to the triangle, if it hits.
fn ray_triangle(o: DVec3, d: DVec3, a: DVec3, b: DVec3, c: DVec3) -> Option<f64> {
    let (e1, e2) = (b - a, c - a);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 0.0).then_some(t)
}

/// Distance from `p` to the segment `a`-`b` on screen, and where along it
/// (0..1) the closest point is.
pub fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let u = if len2 < 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (a.0 + dx * u, a.1 + dy * u);
    ((p.0 - cx).hypot(p.1 - cy), u)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{LineSet, MeshData, RenderObject};
    use cad_core::ids::ElementKind;

    /// A unit square face at z = 0 (Face1), its four edges (Edge1..4) and
    /// corners (Vertex1..4), as one object in slot 0.
    fn square_scene() -> Scene {
        let corners = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
        ];
        let face = PickId::element(0, ElementKind::Face, 1).encode();
        let mut edges = LineSet::new(1.5);
        for i in 0..4 {
            edges.segments.push([corners[i], corners[(i + 1) % 4]]);
            edges
                .pick_ids
                .push(PickId::element(0, ElementKind::Edge, i as u32 + 1).encode());
        }
        let mesh = MeshData {
            positions: corners.to_vec().into(),
            normals: vec![[0.0, 0.0, 1.0]; 4].into(),
            pick_ids: vec![face; 4].into(),
            indices: vec![0, 1, 2, 0, 2, 3],
            edges,
            vertices: corners
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    (
                        *p,
                        PickId::element(0, ElementKind::Vertex, i as u32 + 1).encode(),
                    )
                })
                .collect(),
            bbox: [[0.0; 3], [10.0, 10.0, 0.0]],
            ..Default::default()
        };
        let mut scene = Scene::new();
        let slot = scene.slot_for(&"Body".into());
        scene.objects.push(RenderObject {
            pick_only: false,
            see_through: false,
            faint_edges: false,
            lit_as_body: false,
            painted: false,
            name: "Body".into(),
            slot,
            visible: true,
            highlight: Default::default(),
            color: None,
            group_looks: Vec::new(),
            face_looks: Vec::new(),
            group_solid: Vec::new(),
            uncut: false,
            transform: glam::Mat4::IDENTITY.to_cols_array_2d(),
            shared: None,
            mesh: mesh.into(),
            mesh_version: 1,
        });
        scene
    }

    fn top_camera() -> Camera {
        let mut c = Camera::default();
        c.set_view(crate::camera::StandardView::Top);
        c.fit(DVec3::ZERO, DVec3::new(10.0, 10.0, 0.0));
        c
    }

    fn at(c: &Camera, p: [f64; 3]) -> (f64, f64) {
        c.project(DVec3::from(p), 800.0, 600.0).unwrap()
    }

    #[test]
    fn faces_edges_and_vertices_by_distance() {
        let scene = square_scene();
        let c = top_camera();
        let pick_at = |p: [f64; 3], dx: f64| {
            let (x, y) = at(&c, p);
            pick(&scene, &c, x + dx, y, 800.0, 600.0).map(|h| (h.id.kind, h.id.index))
        };
        assert_eq!(pick_at([5.0, 5.0, 0.0], 0.0), Some((PickKind::Face, 1)));
        assert_eq!(
            pick_at([5.0, 0.0, 0.0], 3.0),
            Some((PickKind::Edge, 1)),
            "near the bottom edge"
        );
        assert_eq!(
            pick_at([10.0, 10.0, 0.0], 2.0),
            Some((PickKind::Vertex, 3)),
            "corners win"
        );
        assert_eq!(pick_at([30.0, 30.0, 0.0], 0.0), None);
    }

    /// A cylinder's face has an axis to look along; a
    /// cone's and a flat face's do not.
    #[test]
    fn a_curved_face_has_an_axis_when_swept_along_a_line() {
        let face = PickId::element(0, ElementKind::Face, 1).encode();
        // a round face about `axis` through the origin, its top ring
        // `top` wide where its bottom is 5: a cylinder when equal
        let round = |top: f32| {
            let mut mesh = MeshData::default();
            let n = 24;
            for k in 0..n {
                let a0 = std::f32::consts::TAU * k as f32 / n as f32;
                let a1 = std::f32::consts::TAU * (k + 1) as f32 / n as f32;
                let base = mesh.positions.len() as u32;
                mesh.positions.extend([
                    [5.0 * a0.cos(), 5.0 * a0.sin(), 0.0],
                    [5.0 * a1.cos(), 5.0 * a1.sin(), 0.0],
                    [top * a1.cos(), top * a1.sin(), 10.0],
                    [top * a0.cos(), top * a0.sin(), 10.0],
                ]);
                mesh.pick_ids.extend([face; 4]);
                mesh.indices
                    .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            mesh
        };
        let (axis, centre) = face_axis(&round(5.0), face).expect("a cylinder's axis");
        assert!(axis.cross(DVec3::Z).length() < 1e-6, "{axis}");
        assert!(
            centre.distance(DVec3::new(0.0, 0.0, 5.0)) < 1e-4,
            "on the axis: {centre}"
        );
        assert_eq!(face_axis(&round(2.0), face), None, "a cone");
        let flat = &square_scene().objects[0].mesh;
        assert_eq!(face_axis(flat, face), None, "a flat face");
    }

    /// `square_scene` with a face one up over it in slot 1, faces only:
    /// what a tool builds over the part (a fill's preview).
    fn lidded() -> Scene {
        let mut scene = square_scene();
        let mut lid = scene.objects[0].clone();
        let slot = scene.slot_for(&"Lid".into());
        lid.name = "Lid".into();
        lid.slot = slot;
        let mesh = Arc::make_mut(&mut lid.mesh);
        // a millimetre over the square's sides, so what it hides of their
        // edges does not hang on a ray along its own edge
        for p in &mut mesh.positions {
            p[0] = p[0] * 1.2 - 1.0;
            p[1] = p[1] * 1.2 - 1.0;
            p[2] = 1.0;
        }
        let face = PickId::element(slot, ElementKind::Face, 1).encode();
        mesh.pick_ids = vec![face; 4].into();
        mesh.edges = LineSet::new(1.5);
        mesh.vertices.clear();
        mesh.bbox = [[-1.0, -1.0, 1.0], [11.0, 11.0, 1.0]];
        mesh.ray_index = Default::default();
        scene.objects.push(lid);
        scene
    }

    /// What a pick leaves out neither picks nor hides: an edge under what
    /// a tool builds is picked through it (a fill spans the edges still to
    /// pick).
    #[test]
    fn a_pick_looks_through_what_it_leaves_out() {
        let scene = lidded();
        let c = top_camera();
        let lid = scene.objects[1].slot;
        // just inside the bottom edge, a pixel or two from it
        let (x, y) = at(&c, [5.0, 0.05, 0.0]);
        let hit = pick(&scene, &c, x, y, 800.0, 600.0).map(|h| (h.id.slot, h.id.kind));
        assert_eq!(hit, Some((lid, PickKind::Face)), "the lid hides the edge");
        let through = pick_among(&scene, &c, x, y, 800.0, 600.0, &|id| id.slot != lid)
            .map(|h| (h.id.slot, h.id.kind, h.id.index));
        assert_eq!(through, Some((0, PickKind::Edge, 1)));
        assert_eq!(pick_edge_of(&scene, 0, &c, x, y, 800.0, 600.0), None);
        let edge = pick_edge_hidden_by(&scene, 0, &c, x, y, 800.0, 600.0, &|id| id.slot != lid)
            .map(|h| (h.id.kind, h.id.index));
        assert_eq!(edge, Some((PickKind::Edge, 1)));
    }

    /// A fill's guides: a vertex of what it builds on
    /// picks through the fill being built, as its edges do; and a curve
    /// of another object (a 3D curve) with them, the nearest on screen.
    #[test]
    fn a_guide_picks_through_what_the_tool_builds() {
        let mut scene = lidded();
        let c = top_camera();
        let lid = scene.objects[1].slot;
        let not_lid = |id: &PickId| id.slot != lid;
        let (x, y) = at(&c, [10.0, 10.0, 0.0]);
        let corner = pick_vertex_hidden_by(&scene, 0, &c, x + 2.0, y, 800.0, 600.0, &not_lid)
            .map(|h| (h.id.slot, h.id.kind, h.id.index));
        assert_eq!(corner, Some((0, PickKind::Vertex, 3)));
        assert_eq!(
            pick_vertex_hidden_by(&scene, 0, &c, x, y, 800.0, 600.0, &|_| true),
            None,
            "under the lid, when it hides"
        );
        let (mx, my) = at(&c, [5.0, 5.0, 0.0]);
        assert_eq!(
            pick_vertex_hidden_by(&scene, 0, &c, mx, my, 800.0, 600.0, &not_lid),
            None,
            "no corner near"
        );
        // a curve across the square, an object of its own
        let mut curve = scene.objects[0].clone();
        let slot = scene.slot_for(&"Curve".into());
        curve.name = "Curve".into();
        curve.slot = slot;
        let mesh = Arc::make_mut(&mut curve.mesh);
        mesh.positions.clear();
        mesh.indices.clear();
        mesh.pick_ids.clear();
        mesh.vertices.clear();
        mesh.edges = LineSet::new(1.5);
        mesh.edges
            .segments
            .push([[0.0, 5.0, 0.0], [10.0, 5.0, 0.0]]);
        mesh.edges
            .pick_ids
            .push(PickId::element(slot, ElementKind::Edge, 1).encode());
        mesh.bbox = [[0.0, 5.0, 0.0], [10.0, 5.0, 0.0]];
        mesh.ray_index = Default::default();
        scene.objects.push(curve);
        let hit = |slots: &[u16], p: [f64; 3]| {
            let (x, y) = at(&c, p);
            pick_edge_among_hidden_by(&scene, slots, &c, x, y + 2.0, 800.0, 600.0, &not_lid)
                .map(|h| (h.id.slot, h.id.index))
        };
        assert_eq!(hit(&[0, slot], [5.0, 5.0, 0.0]), Some((slot, 1)));
        assert_eq!(
            hit(&[0, slot], [5.0, 0.0, 0.0]),
            Some((0, 1)),
            "the square's"
        );
        assert_eq!(hit(&[0], [5.0, 5.0, 0.0]), None, "only what is asked");
    }

    /// An object that picks as one (`Scene::upsert_body`): only
    /// `pick_object` takes its faces, as the object.
    #[test]
    fn a_whole_object_picks_as_one() {
        let mut scene = square_scene();
        let whole = PickId::object(0).encode();
        Arc::make_mut(&mut scene.objects[0].mesh)
            .pick_ids
            .fill(whole);
        let c = top_camera();
        let (x, y) = at(&c, [5.0, 5.0, 0.0]);
        assert_eq!(pick_face(&scene, &c, x, y, 800.0, 600.0), None);
        let hit = pick_object(&scene, &c, x, y, 800.0, 600.0).unwrap();
        assert_eq!((hit.id.slot, hit.id.kind), (0, PickKind::Object));
        let (x, y) = at(&c, [30.0, 30.0, 0.0]);
        assert!(pick_object(&scene, &c, x, y, 800.0, 600.0).is_none());
    }

    /// Two components drawing one mesh each pick as themselves, by a point
    /// and by a box, and an element is found by either's id: the mesh's ids say neither's slot.
    #[test]
    fn components_sharing_a_mesh_pick_as_themselves() {
        use crate::boxpick::{BoxMode, ScreenBox, box_pick};
        let mut scene = square_scene();
        let spare = crate::pick::LAST_SLOT;
        let mesh = Arc::make_mut(&mut scene.objects[0].mesh);
        for id in mesh
            .pick_ids
            .iter_mut()
            .chain(&mut mesh.edges.pick_ids)
            .chain(mesh.vertices.iter_mut().map(|(_, id)| id))
        {
            *id = PickId::in_slot(*id, spare);
        }
        let mut other = scene.objects[0].clone();
        let slot = scene.slot_for(&"Other".into());
        other.name = "Other".into();
        other.slot = slot;
        other.transform =
            glam::Mat4::from_translation(glam::Vec3::new(20.0, 0.0, 0.0)).to_cols_array_2d();
        scene.objects.push(other);
        assert!(Arc::ptr_eq(&scene.objects[0].mesh, &scene.objects[1].mesh));
        let mut c = top_camera();
        c.fit(DVec3::ZERO, DVec3::new(30.0, 10.0, 0.0));
        let hit = |p: [f64; 3]| {
            let (x, y) = at(&c, p);
            pick(&scene, &c, x, y, 800.0, 600.0).map(|h| (h.id.slot, h.id.kind, h.id.index))
        };
        for (own, dx) in [(0, 0.0), (slot, 20.0)] {
            assert_eq!(hit([dx + 5.0, 5.0, 0.0]), Some((own, PickKind::Face, 1)));
            assert_eq!(hit([dx + 5.0, 0.0, 0.0]), Some((own, PickKind::Edge, 1)));
            assert_eq!(
                hit([dx + 10.0, 10.0, 0.0]),
                Some((own, PickKind::Vertex, 3))
            );
            let id = |kind| PickId::element(own, kind, 1).encode();
            let mesh = &scene.objects[0].mesh;
            assert!(face_frame(mesh, id(ElementKind::Face)).is_some_and(|f| f.2));
            assert!(edge_frame(mesh, id(ElementKind::Edge)).is_some());
            assert!(edge_direction(mesh, id(ElementKind::Edge)).is_some());
        }
        let all = ScreenBox::new((0.0, 0.0), (800.0, 600.0));
        let boxed = |kind| -> Vec<u16> {
            box_pick(
                &scene,
                &c,
                800.0,
                600.0,
                all,
                BoxMode::Window,
                kind,
                &|_| true,
            )
            .iter()
            .map(|id| id.slot)
            .collect()
        };
        assert_eq!(boxed(PickKind::Face), vec![0, slot]);
        assert_eq!(boxed(PickKind::Edge), [[0; 4], [slot; 4]].concat());
        assert_eq!(boxed(PickKind::Vertex), [[0; 4], [slot; 4]].concat());
    }

    /// A component placed in an assembly picks where its transform puts
    /// it, and its box does too.
    #[test]
    fn placed_objects_pick_where_they_are() {
        let mut scene = square_scene();
        scene.objects[0].transform =
            glam::Mat4::from_translation(glam::Vec3::new(20.0, 0.0, 0.0)).to_cols_array_2d();
        let mut c = Camera::default();
        c.set_view(crate::camera::StandardView::Top);
        c.fit(DVec3::ZERO, DVec3::new(30.0, 10.0, 0.0));
        let pick_at = |p: [f64; 3], dx: f64| {
            let (x, y) = at(&c, p);
            pick(&scene, &c, x + dx, y, 800.0, 600.0).map(|h| (h.id.kind, h.id.index))
        };
        assert_eq!(pick_at([25.0, 5.0, 0.0], 0.0), Some((PickKind::Face, 1)));
        assert_eq!(pick_at([5.0, 5.0, 0.0], 0.0), None, "not where it was");
        assert_eq!(pick_at([30.0, 10.0, 0.0], 2.0), Some((PickKind::Vertex, 3)));
        assert_eq!(pick_at([25.0, 0.0, 0.0], 3.0), Some((PickKind::Edge, 1)));
        let [lo, hi] = scene.bounds().unwrap();
        assert_eq!((lo[0], hi[0]), (20.0, 30.0));
    }

    /// A section view: what it cuts away does not pick; a
    /// solid's inside seen through the cut hides what is behind the cut
    /// but picks nothing.
    #[test]
    fn a_section_cuts_away_picks_and_its_cut_face_hides() {
        let mut scene = square_scene();
        let c = top_camera();
        let pick_at = |scene: &Scene, p: [f64; 3]| {
            let (x, y) = at(&c, p);
            pick(scene, &c, x, y, 800.0, 600.0).map(|h| (h.id.kind, h.id.index))
        };
        // cut away x > 5 on the face, slanting so the view crosses it
        scene.section = Some(crate::scene::SectionPlane {
            origin: [5.0, 0.0, 0.0],
            normal: [1.0, 0.0, 1.0],
        });
        assert_eq!(pick_at(&scene, [2.0, 5.0, 0.0]), Some((PickKind::Face, 1)));
        assert_eq!(pick_at(&scene, [8.0, 5.0, 0.0]), None, "cut away");
        assert_eq!(
            pick_at(&scene, [10.0, 10.0, 0.0]),
            None,
            "nor its corner beyond the plane"
        );
        // seen from below (wound away from the eye) and a solid: the cut
        // face, nothing to pick; a surface's back picks
        Arc::make_mut(&mut scene.objects[0].mesh).indices = vec![0, 2, 1, 0, 3, 2];
        assert_eq!(pick_at(&scene, [2.0, 5.0, 0.0]), Some((PickKind::Face, 1)));
        scene.objects[0].group_solid = vec![true];
        assert_eq!(pick_at(&scene, [2.0, 5.0, 0.0]), None, "a cut face");
        scene.section = None;
        assert_eq!(pick_at(&scene, [2.0, 5.0, 0.0]), Some((PickKind::Face, 1)));
    }

    /// A face met before the cut's inside picks under a section: a slab seen from above, the cut taking the half
    /// at the front of the eye, picks its top where the top is kept, the
    /// ray crossing the cut above it; where the top is cut away the ray
    /// crosses the cut inside the slab, a cut face, nothing to pick.
    #[test]
    fn a_face_met_before_the_cut_picks_under_a_section() {
        let mut scene = square_scene();
        let top = PickId::element(0, ElementKind::Face, 1).encode();
        let bottom = PickId::element(0, ElementKind::Face, 2).encode();
        let mut pick_ids = vec![top; 4];
        pick_ids.extend([bottom; 4]);
        let mut normals = vec![[0.0, 0.0, 1.0]; 4];
        normals.extend([[0.0, 0.0, -1.0]; 4]);
        // the top at z = 10 wound up, the bottom at z = 0 wound down
        scene.objects[0].mesh = Arc::new(MeshData {
            positions: vec![
                [0.0, 0.0, 10.0],
                [10.0, 0.0, 10.0],
                [10.0, 10.0, 10.0],
                [0.0, 10.0, 10.0],
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ]
            .into(),
            normals: normals.into(),
            pick_ids: pick_ids.into(),
            indices: vec![0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6],
            bbox: [[0.0; 3], [10.0, 10.0, 10.0]],
            ..Default::default()
        });
        scene.objects[0].group_solid = vec![true];
        // cut away x + z > 15: the top where x > 5, the eye's side of it
        scene.section = Some(crate::scene::SectionPlane {
            origin: [5.0, 0.0, 10.0],
            normal: [1.0, 0.0, 1.0],
        });
        let c = top_camera();
        let pick_at = |scene: &Scene, p: [f64; 3]| {
            let (x, y) = at(&c, p);
            pick(scene, &c, x, y, 800.0, 600.0).map(|h| (h.id.kind, h.id.index))
        };
        assert_eq!(
            pick_at(&scene, [2.0, 5.0, 10.0]),
            Some((PickKind::Face, 1)),
            "the top, met before the inside"
        );
        assert_eq!(
            pick_at(&scene, [8.0, 5.0, 10.0]),
            None,
            "the inside through the cut"
        );
        scene.section = None;
        assert_eq!(pick_at(&scene, [8.0, 5.0, 10.0]), Some((PickKind::Face, 1)));
    }

    #[test]
    fn the_outside_of_a_face_is_where_it_looks() {
        let scene = square_scene();
        let o = DVec3::new(3.0, 3.0, 0.0);
        assert_eq!(outside_of(&scene, o, DVec3::Z), Some(1.0));
        assert_eq!(outside_of(&scene, o, -DVec3::Z), Some(-1.0), "flipped");
        let above = DVec3::new(3.0, 3.0, 1.0);
        assert_eq!(outside_of(&scene, above, DVec3::Z), None, "no face there");
        assert_eq!(outside_of(&scene, o, DVec3::X), None, "across the face");
    }

    #[test]
    fn a_point_under_a_face_is_hidden_one_on_it_is_not() {
        let scene = square_scene();
        let c = top_camera();
        let below = DVec3::new(5.0, 5.0, -1.0);
        let (x, y) = at(&c, below.to_array());
        assert!(hides(&scene, &c, below, x, y, 800.0, 600.0));
        let on = DVec3::new(5.0, 5.0, 0.0);
        assert!(!hides(&scene, &c, on, x, y, 800.0, 600.0));
        let beside = DVec3::new(15.0, 5.0, -1.0);
        let (x, y) = at(&c, beside.to_array());
        assert!(!hides(&scene, &c, beside, x, y, 800.0, 600.0));
    }

    #[test]
    fn face_and_edge_frames() {
        // Two faces of a box meeting at the edge x = 10, y = 0..10, z = 0:
        // the top (z = 0, normal +z) and a side (x = 10, normal +x).
        let face = |i| PickId::element(0, ElementKind::Face, i).encode();
        let edge = PickId::element(0, ElementKind::Edge, 1).encode();
        let mut edges = LineSet::new(1.5);
        edges.segments.push([[10.0, 0.0, 0.0], [10.0, 10.0, 0.0]]);
        edges.pick_ids.push(edge);
        let mesh = MeshData {
            positions: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 0.0, -5.0],
                [10.0, 10.0, -5.0],
                [10.0, 10.0, 0.0],
            ]
            .into(),
            normals: vec![[0.0; 3]; 8].into(),
            pick_ids: vec![
                face(1),
                face(1),
                face(1),
                face(1),
                face(2),
                face(2),
                face(2),
                face(2),
            ]
            .into(),
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
            edges,
            vertices: vec![],
            bbox: [[0.0, 0.0, -5.0], [10.0, 10.0, 0.0]],
            ..Default::default()
        };
        let (centre, normal, flat) = face_frame(&mesh, face(1)).unwrap();
        assert!(flat);
        assert!(centre.distance(DVec3::new(5.0, 5.0, 0.0)) < 1e-9);
        assert!((normal.z.abs() - 1.0).abs() < 1e-9);
        let (mid, dir) = edge_frame(&mesh, edge).unwrap();
        assert!(mid.distance(DVec3::new(10.0, 5.0, 0.0)) < 1e-9);
        // Between the two faces' normals: along (+x or -x) and (+z or -z)
        // equally, whatever the winding.
        assert!(
            (dir.x.abs() - dir.z.abs()).abs() < 1e-9 && dir.y.abs() < 1e-9,
            "{dir}"
        );
    }

    /// A face that closes on itself is not flat, though its triangles'
    /// normals come to nothing, square to every corner.
    #[test]
    fn a_face_right_round_is_not_flat() {
        let face = PickId::element(0, ElementKind::Face, 1).encode();
        for sides in [4_u32, 12, 37] {
            let at = |k: u32, z: f32| {
                let t = std::f64::consts::TAU * f64::from(k % sides) / f64::from(sides);
                [(15.0 * t.cos()) as f32, (15.0 * t.sin()) as f32, z]
            };
            let mesh = MeshData {
                positions: (0..sides).flat_map(|k| [at(k, 0.0), at(k, 20.0)]).collect(),
                pick_ids: vec![face; 2 * sides as usize].into(),
                indices: (0..sides)
                    .flat_map(|k| {
                        let (a, b) = (2 * k, 2 * ((k + 1) % sides));
                        [a, b, b + 1, a, b + 1, a + 1]
                    })
                    .collect(),
                ..Default::default()
            };
            let (_, _, flat) = face_frame(&mesh, face).unwrap();
            assert!(!flat, "a tube of {sides} sides");
        }
    }

    #[test]
    fn rays_and_segments() {
        let t = ray_triangle(
            DVec3::new(0.2, 0.2, 5.0),
            DVec3::NEG_Z,
            DVec3::ZERO,
            DVec3::X,
            DVec3::Y,
        );
        assert_eq!(t, Some(5.0));
        assert!(
            ray_triangle(
                DVec3::new(2.0, 2.0, 5.0),
                DVec3::NEG_Z,
                DVec3::ZERO,
                DVec3::X,
                DVec3::Y
            )
            .is_none()
        );
        let (dist, u) = segment_distance((5.0, 3.0), (0.0, 0.0), (10.0, 0.0));
        assert_eq!((dist, u), (3.0, 0.5));
    }
}

/// The runs pick what testing every triangle and segment picked, and how fast (a measurement).
#[cfg(test)]
mod index {
    use super::*;
    use crate::scene::{LineSet, MeshData, RenderObject};
    use cad_core::ids::ElementKind;

    /// A wavy sheet of `n` x `n` quads (2 n² triangles), a face a row,
    /// an edge polyline a row, a vertex a row end.
    fn big_scene(n: usize) -> Scene {
        let mut positions = vec![];
        let mut pick_ids = vec![];
        let mut indices = vec![];
        let size = 1000.0 / n as f32;
        for i in 0..n {
            let face = PickId::element(0, ElementKind::Face, i as u32 + 1).encode();
            for j in 0..n {
                let p = |a: usize, b: usize| {
                    let (x, y) = (a as f32 * size, b as f32 * size);
                    [x, y, (x * 0.05).sin() * 20.0 + (y * 0.03).cos() * 10.0]
                };
                let base = positions.len() as u32;
                for q in [p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1)] {
                    positions.push(q);
                    pick_ids.push(face);
                }
                indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
        let mut edges = LineSet::new(1.5);
        let mut vertices = vec![];
        for i in 0..n {
            let id = PickId::element(0, ElementKind::Edge, i as u32 + 1).encode();
            for j in 0..n / 5 {
                let y0 = (j * 5) as f32 * size;
                let y1 = ((j + 1) * 5) as f32 * size;
                let x = i as f32 * size;
                edges.segments.push([[x, y0, 0.0], [x, y1, 0.0]]);
                edges.pick_ids.push(id);
            }
            vertices.push((
                [i as f32 * size, 0.0, 0.0],
                PickId::element(0, ElementKind::Vertex, i as u32 + 1).encode(),
            ));
        }
        let mesh = MeshData {
            normals: vec![[0.0, 0.0, 1.0]; positions.len()].into(),
            positions: positions.into(),
            pick_ids: pick_ids.into(),
            indices,
            edges,
            vertices,
            bbox: [[0.0, 0.0, -30.0], [1000.0, 1000.0, 30.0]],
            ..Default::default()
        };
        let mut scene = Scene::new();
        let slot = scene.slot_for(&"Body".into());
        scene.objects.push(RenderObject {
            pick_only: false,
            see_through: false,
            faint_edges: false,
            lit_as_body: false,
            painted: false,
            name: "Body".into(),
            slot,
            visible: true,
            highlight: Default::default(),
            color: None,
            group_looks: Vec::new(),
            face_looks: Vec::new(),
            group_solid: Vec::new(),
            uncut: false,
            transform: glam::Mat4::IDENTITY.to_cols_array_2d(),
            shared: None,
            mesh: mesh.into(),
            mesh_version: 1,
        });
        scene
    }

    /// `scene` with its triangles in a scattered order (boxes that
    /// overlap), its object placed by `transform`.
    fn scattered(n: usize, transform: glam::Mat4) -> Scene {
        let mut scene = big_scene(n);
        let obj = &mut scene.objects[0];
        let mesh = Arc::make_mut(&mut obj.mesh);
        let tris = mesh.indices.len() / 3;
        let mut order: Vec<usize> = (0..tris).collect();
        let mut seed = 12345u64;
        for i in (1..tris).rev() {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            order.swap(i, (seed >> 33) as usize % (i + 1));
        }
        let old = std::mem::take(&mut mesh.indices);
        mesh.indices = order
            .iter()
            .flat_map(|&t| old[t * 3..t * 3 + 3].to_vec())
            .collect();
        obj.transform = transform.to_cols_array_2d();
        obj.group_solid = vec![true];
        scene
    }

    #[test]
    fn the_runs_pick_what_every_triangle_picked() {
        let moved = glam::Mat4::from_rotation_z(0.4)
            * glam::Mat4::from_translation(glam::Vec3::new(30.0, -20.0, 5.0));
        let section = crate::scene::SectionPlane {
            origin: [500.0, 500.0, 0.0],
            normal: [0.6, 0.0, 0.8],
        };
        for (transform, cut) in [
            (glam::Mat4::IDENTITY, None),
            (moved, None),
            (glam::Mat4::IDENTITY, Some(section)),
        ] {
            let mut indexed = scattered(40, transform);
            indexed.section = cut;
            let mut every = scattered(40, transform);
            every.section = cut;
            let mesh = Arc::make_mut(&mut every.objects[0].mesh);
            mesh.ray_index = RayIndex::whole(mesh);
            for perspective in [false, true] {
                let mut c = Camera::default();
                c.set_view(crate::camera::StandardView::Isometric);
                if perspective {
                    c.projection = crate::camera::Projection::Perspective { fov_deg: 40.0 };
                }
                c.fit(
                    DVec3::new(0.0, 0.0, -30.0),
                    DVec3::new(1000.0, 1000.0, 30.0),
                );
                let (w, h) = (800.0, 500.0);
                let mut met = 0;
                for i in 0..40 {
                    for j in 0..25 {
                        let (x, y) = (i as f64 * 20.0 + 3.0, j as f64 * 20.0 + 7.0);
                        let got = pick(&indexed, &c, x, y, w, h);
                        assert_eq!(got, pick(&every, &c, x, y, w, h), "pick at {x}, {y}");
                        assert_eq!(
                            hides(&indexed, &c, DVec3::ZERO, x, y, w, h),
                            hides(&every, &c, DVec3::ZERO, x, y, w, h)
                        );
                        met += usize::from(got.is_some());
                    }
                }
                assert!(met > 50, "the part is under the view: {met}");
            }
        }
    }

    #[test]
    #[ignore = "a measurement"]
    fn pick_time_on_a_big_mesh() {
        let scene = big_scene(500);
        let tris: usize = scene.objects.iter().map(|o| o.mesh.indices.len() / 3).sum();
        let segs: usize = scene
            .objects
            .iter()
            .map(|o| o.mesh.edges.segments.len())
            .sum();
        let mut c = Camera::default();
        c.set_view(crate::camera::StandardView::Isometric);
        c.fit(
            DVec3::new(0.0, 0.0, -30.0),
            DVec3::new(1000.0, 1000.0, 30.0),
        );
        let (w, h) = (1600.0, 1000.0);
        let t = std::time::Instant::now();
        let _ = pick(&scene, &c, 10.0, 10.0, w, h);
        eprintln!("first pick (makes the index): {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let mut hits = 0;
        for k in 0..20 {
            if pick(&scene, &c, 400.0 + k as f64 * 40.0, 500.0, w, h).is_some() {
                hits += 1;
            }
        }
        let each = t.elapsed() / 20;
        let t = std::time::Instant::now();
        for k in 0..20 {
            let _ = hides(
                &scene,
                &c,
                DVec3::ZERO,
                400.0 + k as f64 * 40.0,
                500.0,
                w,
                h,
            );
        }
        let hide = t.elapsed() / 20;
        let t = std::time::Instant::now();
        let _ = face_frame(
            &scene.objects[0].mesh,
            PickId::element(0, ElementKind::Face, 250).encode(),
        );
        let frame = t.elapsed();
        eprintln!(
            "{tris} triangles, {segs} edge segments: pick {each:?} ({hits}/20 hit), hides {hide:?}, face_frame {frame:?}"
        );
    }
}
