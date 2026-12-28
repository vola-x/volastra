//! Box selection over the model: what of the solids shows
//! in a box dragged over the view. Dragged left to right it takes what
//! lies wholly inside it (window), right to left what it touches
//! (crossing). Only what shows
//! is taken: a face, edge or vertex hidden behind a face is not, and
//! neither is what a section view cuts away.
//!
//! What shows is found as the GPU's depth test finds it, on the CPU: the
//! solids' triangles in the box are drawn into a grid of cells over it,
//! each keeping the nearest triangle's depth and pick id. A face shows when
//! it won a cell, or when its triangle inside the box is not behind what
//! won the cell its middle is in (a face smaller than a cell); an edge or
//! a vertex, when a point of it in the box is not behind its cell's
//! nearest, or a cell beside it (on a silhouette, the cell may be the face
//! it bounds or what lies beyond). Only the runs of triangles and edge
//! segments whose boxes reach the box are drawn and projected
//! (`raypick::RayIndex`), so a small box on a big part costs little.

use crate::camera::{Camera, Projector};
use crate::pick::{PickId, PickKind};
use crate::raypick::placer;
use crate::scene::Scene;
use glam::DVec3;
use std::collections::{HashMap, HashSet};

/// The most cells the grid has: a box larger than this many pixels is
/// drawn into cells of a few pixels each.
const MAX_CELLS: f64 = 250_000.0;

/// A box on screen, view pixels, from any two corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenBox {
    pub min: (f64, f64),
    pub max: (f64, f64),
}

impl ScreenBox {
    pub fn new(a: (f64, f64), b: (f64, f64)) -> Self {
        Self {
            min: (a.0.min(b.0), a.1.min(b.1)),
            max: (a.0.max(b.0), a.1.max(b.1)),
        }
    }

    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.min.0 && x <= self.max.0 && y >= self.min.1 && y <= self.max.1
    }

    fn overlaps(&self, lo: (f64, f64), hi: (f64, f64)) -> bool {
        lo.0 <= self.max.0 && hi.0 >= self.min.0 && lo.1 <= self.max.1 && hi.1 >= self.min.1
    }

    /// The part of the segment `a`–`b` inside the box, as parameters
    /// along it (Liang–Barsky), if any.
    fn clip(&self, a: (f64, f64), b: (f64, f64)) -> Option<(f64, f64)> {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, q) in [
            (-dx, a.0 - self.min.0),
            (dx, self.max.0 - a.0),
            (-dy, a.1 - self.min.1),
            (dy, self.max.1 - a.1),
        ] {
            if p.abs() < 1e-12 {
                if q < 0.0 {
                    return None;
                }
                continue;
            }
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
            if t0 > t1 {
                return None;
            }
        }
        Some((t0, t1))
    }
}

/// Window (left to right: wholly inside) or crossing (right to left:
/// touched).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxMode {
    Window,
    Crossing,
}

impl BoxMode {
    /// A box dragged from `from` to `to`: window when dragged rightwards.
    pub fn of_drag(from: (f64, f64), to: (f64, f64)) -> Self {
        if to.0 >= from.0 {
            BoxMode::Window
        } else {
            BoxMode::Crossing
        }
    }
}

/// The nearest depth and pick id in each cell of the box.
struct Grid {
    rect: ScreenBox,
    cell: f64,
    cols: usize,
    rows: usize,
    depth: Vec<f64>,
    id: Vec<u32>,
}

impl Grid {
    fn new(rect: ScreenBox) -> Self {
        let (w, h) = (
            (rect.max.0 - rect.min.0).max(1.0),
            (rect.max.1 - rect.min.1).max(1.0),
        );
        let cell = ((w * h) / MAX_CELLS).sqrt().max(1.0);
        let (cols, rows) = ((w / cell).ceil() as usize, (h / cell).ceil() as usize);
        Self {
            rect,
            cell,
            cols,
            rows,
            depth: vec![f64::INFINITY; cols * rows],
            id: vec![0; cols * rows],
        }
    }

    /// The cell a point of the box is in.
    fn at(&self, (x, y): (f64, f64)) -> Option<(usize, usize)> {
        if !self.rect.contains((x, y)) {
            return None;
        }
        let c = (((x - self.rect.min.0) / self.cell) as usize).min(self.cols - 1);
        let r = (((y - self.rect.min.1) / self.cell) as usize).min(self.rows - 1);
        Some((c, r))
    }

    /// Draws a triangle, its corners' pixels and depths, as `id`.
    fn draw(&mut self, [a, b, c]: [(f64, f64, f64); 3], id: u32) {
        let lo = (a.0.min(b.0).min(c.0), a.1.min(b.1).min(c.1));
        let hi = (a.0.max(b.0).max(c.0), a.1.max(b.1).max(c.1));
        if !self.rect.overlaps(lo, hi) {
            return;
        }
        let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        if area.abs() < 1e-12 {
            return;
        }
        let col = |x: f64| ((x - self.rect.min.0) / self.cell).floor();
        let row = |y: f64| ((y - self.rect.min.1) / self.cell).floor();
        let c0 = col(lo.0).max(0.0) as usize;
        let c1 = (col(hi.0).max(0.0) as usize).min(self.cols - 1);
        let r0 = row(lo.1).max(0.0) as usize;
        let r1 = (row(hi.1).max(0.0) as usize).min(self.rows - 1);
        for r in r0..=r1 {
            let y = self.rect.min.1 + (r as f64 + 0.5) * self.cell;
            for cc in c0..=c1 {
                let x = self.rect.min.0 + (cc as f64 + 0.5) * self.cell;
                // barycentric weights of (x, y)
                let wa = ((b.0 - x) * (c.1 - y) - (b.1 - y) * (c.0 - x)) / area;
                let wb = ((c.0 - x) * (a.1 - y) - (c.1 - y) * (a.0 - x)) / area;
                let wc = 1.0 - wa - wb;
                if wa < -1e-9 || wb < -1e-9 || wc < -1e-9 {
                    continue;
                }
                let depth = wa * a.2 + wb * b.2 + wc * c.2;
                let k = r * self.cols + cc;
                if depth < self.depth[k] {
                    self.depth[k] = depth;
                    self.id[k] = id;
                }
            }
        }
    }

    /// Whether a point at `depth`, at pixel `p` of the box, is not behind
    /// what was drawn in its cell (`spread` 0), or in any of the cells
    /// round it (`spread` 1), by more than `slack`. Round it: a point on a
    /// silhouette has the face it bounds, or what lies beyond, in its
    /// cell, and an edge behind a silhouette (a cube's back edge, seen
    /// face-on) has the face in front beside it.
    fn shows(&self, p: (f64, f64), depth: f64, slack: f64, spread: usize) -> bool {
        let Some((c, r)) = self.at(p) else {
            return false;
        };
        let rows = r.saturating_sub(spread)..=(r + spread).min(self.rows - 1);
        rows.into_iter().all(|r| {
            (c.saturating_sub(spread)..=(c + spread).min(self.cols - 1))
                .all(|c| depth <= self.depth[r * self.cols + c] + slack)
        })
    }
}

/// A point projected: pixel and depth along the line of sight.
fn project(view: &Projector, eye: DVec3, forward: DVec3, p: DVec3) -> Option<(f64, f64, f64)> {
    let (x, y) = view.project(p)?;
    Some((x, y, (p - eye).dot(forward)))
}

/// What of the solids' `kind` (faces, edges, vertices, or whole objects
/// with `PickKind::Object`) shows in the box `rect` of a `w` x `h` view,
/// window or crossing. Of the ids `takes` takes; what it leaves out
/// neither is taken nor hides anything (a tool's preview). In the order
/// of the scene's objects, then of their elements.
#[allow(clippy::too_many_arguments)]
pub fn box_pick(
    scene: &Scene,
    camera: &Camera,
    w: f64,
    h: f64,
    rect: ScreenBox,
    mode: BoxMode,
    kind: PickKind,
    takes: &dyn Fn(&PickId) -> bool,
) -> Vec<PickId> {
    let view = camera.projector(w, h);
    let eye = camera.eye();
    let forward = -camera.direction();
    // a section's own cut faces lie on its plane: never cut away
    let cut = |obj: &crate::scene::RenderObject, p: DVec3| {
        !obj.uncut && scene.section.is_some_and(|s| s.cuts(p))
    };
    let mut grid = Grid::new(rect);
    // a few pixels' worth of world units: a face's middle is not behind
    // the cell it is in; an edge or a corner is not behind the faces it
    // bounds, which slope away from it across the cells round it
    let slack = 2.0 * grid.cell * camera.units_per_pixel(h);
    let edge_slack = 2.0 * slack;
    // what is see-through is neither taken nor hides anything
    let objects: Vec<_> = scene
        .objects
        .iter()
        .filter(|o| o.visible && !o.see_through)
        .collect();
    // A run's corners on screen: whether what it holds may be in the box.
    let reaches = |place: &dyn Fn([f32; 3]) -> DVec3, min: DVec3, max: DVec3| {
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for k in 0..8 {
            let pick = |axis: usize| {
                if k >> axis & 1 == 0 {
                    min[axis]
                } else {
                    max[axis]
                }
            };
            let corner = [pick(0) as f32, pick(1) as f32, pick(2) as f32];
            let Some((x, y)) = view.project(place(corner)) else {
                return true;
            };
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        rect.overlaps(lo, hi)
    };

    // the faces drawn into the grid, and for each face whether all of it
    // is inside the box and whether a triangle of it shows there
    let mut inside: HashMap<u32, bool> = HashMap::new();
    let mut seen: HashSet<u32> = HashSet::new();
    let mut middles: Vec<(u32, (f64, f64, f64))> = Vec::new();
    for obj in &objects {
        let m = &obj.mesh;
        let place = placer(obj);
        let index = m.ray_index.runs(m);
        for run in &index.runs {
            let tris = m.indices[run.first * 3..(run.first + run.count) * 3].chunks_exact(3);
            if !reaches(&place, run.min, run.max) {
                // wholly outside the box: its faces are not wholly in it
                for tri in tris {
                    if let Some(id) = m.pick_ids.get(tri[0] as usize) {
                        inside.insert(obj.id(*id), false);
                    }
                }
                continue;
            }
            for tri in tris {
                let Some(raw) = m.pick_ids.get(tri[0] as usize).map(|id| obj.id(*id)) else {
                    continue;
                };
                let p = |i: u32| place(m.positions[i as usize]);
                let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
                let middle = (a + b + c) / 3.0;
                let corners = [a, b, c].map(|q| project(&view, eye, forward, q));
                let [Some(sa), Some(sb), Some(sc)] = corners else {
                    inside.insert(raw, false);
                    continue;
                };
                let all_in = [sa, sb, sc].iter().all(|q| rect.contains((q.0, q.1)));
                let entry = inside.entry(raw).or_insert(true);
                *entry &= all_in;
                if cut(obj, middle) {
                    continue;
                }
                let id = PickId::decode(raw);
                // what is not taken neither picks nor hides
                if id.is_none_or(|id| !takes(&id)) {
                    continue;
                }
                grid.draw([sa, sb, sc], raw);
                if let Some(q) = project(&view, eye, forward, middle)
                    && rect.contains((q.0, q.1))
                {
                    middles.push((raw, q));
                }
            }
        }
    }
    for &id in &grid.id {
        if id != 0 {
            seen.insert(id);
        }
    }
    // a face smaller than a cell: its middle, not behind its cell's
    for (raw, q) in &middles {
        if !seen.contains(raw) && grid.shows((q.0, q.1), q.2, slack, 0) {
            seen.insert(*raw);
        }
    }

    let mut out: Vec<PickId> = Vec::new();
    let mut push = |id: PickId| {
        if !out.contains(&id) {
            out.push(id);
        }
    };
    match kind {
        PickKind::Face => {
            for obj in &objects {
                let m = &obj.mesh;
                let mut last = None;
                for &raw in &m.pick_ids {
                    if last == Some(raw) {
                        continue;
                    }
                    last = Some(raw);
                    let raw = obj.id(raw);
                    let Some(id) = PickId::decode(raw).filter(|i| i.kind == PickKind::Face) else {
                        continue;
                    };
                    let whole = inside.get(&raw).copied().unwrap_or(false);
                    let ok = seen.contains(&raw) && (mode == BoxMode::Crossing || whole);
                    if ok && takes(&id) {
                        push(id);
                    }
                }
            }
        }
        PickKind::Edge => {
            for obj in &objects {
                let place = placer(obj);
                let edges = &obj.mesh.edges;
                let index = obj.mesh.ray_index.runs(&obj.mesh);
                let mut whole: HashMap<u32, bool> = HashMap::new();
                let mut shown: Vec<u32> = Vec::new();
                for run in &index.edge_runs {
                    let range = run.first..run.first + run.count;
                    if !reaches(&place, run.min, run.max) {
                        for i in range {
                            if let Some(&id) = edges.pick_ids.get(i) {
                                whole.insert(obj.id(id), false);
                            }
                        }
                        continue;
                    }
                    for i in range {
                        let Some(raw) = edges.pick_ids.get(i).map(|id| obj.id(*id)) else {
                            continue;
                        };
                        let [a, b] = edges.segments[i];
                        let (pa, pb) = (place(a), place(b));
                        let (Some(sa), Some(sb)) = (
                            project(&view, eye, forward, pa),
                            project(&view, eye, forward, pb),
                        ) else {
                            whole.insert(raw, false);
                            continue;
                        };
                        let all_in = rect.contains((sa.0, sa.1)) && rect.contains((sb.0, sb.1));
                        *whole.entry(raw).or_insert(true) &= all_in;
                        if shown.contains(&raw) {
                            continue;
                        }
                        let Some((t0, t1)) = rect.clip((sa.0, sa.1), (sb.0, sb.1)) else {
                            continue;
                        };
                        // inside it, not at its ends: a hidden edge's end
                        // is often a corner that shows
                        let sees = [0.2, 0.5, 0.8].into_iter().any(|k| {
                            let p = pa.lerp(pb, t0 + (t1 - t0) * k);
                            !cut(obj, p)
                                && project(&view, eye, forward, p)
                                    .is_some_and(|q| grid.shows((q.0, q.1), q.2, edge_slack, 1))
                        });
                        if sees {
                            shown.push(raw);
                        }
                    }
                }
                for raw in shown {
                    let ok = mode == BoxMode::Crossing || whole.get(&raw).copied() == Some(true);
                    if let Some(id) = PickId::decode(raw).filter(|id| ok && takes(id)) {
                        push(id);
                    }
                }
            }
        }
        PickKind::Vertex => {
            for obj in &objects {
                let place = placer(obj);
                for (p, raw) in &obj.mesh.vertices {
                    let p = place(*p);
                    if cut(obj, p) {
                        continue;
                    }
                    let shows = project(&view, eye, forward, p)
                        .is_some_and(|q| grid.shows((q.0, q.1), q.2, edge_slack, 1));
                    if let Some(id) = obj.pick(*raw).filter(|id| shows && takes(id)) {
                        push(id);
                    }
                }
            }
        }
        PickKind::Object => {
            let slots: HashSet<u16> = seen
                .iter()
                .filter_map(|raw| PickId::decode(*raw).map(|id| id.slot))
                .collect();
            for obj in &objects {
                if !slots.contains(&obj.slot) || !takes(&PickId::object(obj.slot)) {
                    continue;
                }
                let place = placer(obj);
                let whole = mode == BoxMode::Crossing
                    || obj
                        .mesh
                        .positions
                        .iter()
                        .all(|p| view.project(place(*p)).is_some_and(|q| rect.contains(q)));
                if whole {
                    push(PickId::object(obj.slot));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{LineSet, MeshData, RenderObject};
    use cad_core::ids::ElementKind;

    /// A 10 mm cube at the origin, its six faces (Face1 the top), twelve
    /// edges and eight corners, as one object named `name` placed at
    /// `at`; its triangles wound outward.
    fn cube(scene: &mut Scene, name: &str, at: DVec3) {
        let slot = scene.slot_for(&name.into());
        let v = |x: f64, y: f64, z: f64| {
            let p = at + DVec3::new(x, y, z) * 10.0;
            [p.x as f32, p.y as f32, p.z as f32]
        };
        // each face: its corners anticlockwise from outside
        let faces = [
            [v(0., 0., 1.), v(1., 0., 1.), v(1., 1., 1.), v(0., 1., 1.)], // top
            [v(0., 0., 0.), v(0., 1., 0.), v(1., 1., 0.), v(1., 0., 0.)], // bottom
            [v(0., 0., 0.), v(1., 0., 0.), v(1., 0., 1.), v(0., 0., 1.)], // front
            [v(1., 1., 0.), v(0., 1., 0.), v(0., 1., 1.), v(1., 1., 1.)], // back
            [v(0., 1., 0.), v(0., 0., 0.), v(0., 0., 1.), v(0., 1., 1.)], // left
            [v(1., 0., 0.), v(1., 1., 0.), v(1., 1., 1.), v(1., 0., 1.)], // right
        ];
        let mut mesh = MeshData::default();
        for (f, quad) in faces.iter().enumerate() {
            let id = PickId::element(slot, ElementKind::Face, f as u32 + 1).encode();
            let base = mesh.positions.len() as u32;
            mesh.positions.extend_from_slice(quad);
            mesh.normals.extend([[0.0, 0.0, 1.0]; 4]);
            mesh.pick_ids.extend([id; 4]);
            mesh.indices
                .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let corners: Vec<[f32; 3]> = (0..8)
            .map(|k| v((k & 1) as f64, (k >> 1 & 1) as f64, (k >> 2 & 1) as f64))
            .collect();
        let mut edges = LineSet::new(1.5);
        let mut n = 0;
        for a in 0..8usize {
            for bit in [1, 2, 4] {
                let b = a | bit;
                if b != a {
                    n += 1;
                    edges.segments.push([corners[a], corners[b]]);
                    edges
                        .pick_ids
                        .push(PickId::element(slot, ElementKind::Edge, n).encode());
                }
            }
        }
        mesh.edges = edges;
        mesh.vertices = corners
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    *p,
                    PickId::element(slot, ElementKind::Vertex, i as u32 + 1).encode(),
                )
            })
            .collect();
        let lo = v(0., 0., 0.);
        let hi = v(1., 1., 1.);
        mesh.bbox = [lo, hi];
        scene.objects.push(RenderObject {
            pick_only: false,
            see_through: false,
            faint_edges: false,
            lit_as_body: false,
            painted: false,
            name: name.into(),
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
    }

    const W: f64 = 800.0;
    const H: f64 = 600.0;

    /// Isometric, both cubes in view: `A` at the origin, `B` 30 mm along X.
    fn two_cubes() -> (Scene, Camera) {
        let mut scene = Scene::new();
        cube(&mut scene, "A", DVec3::ZERO);
        cube(&mut scene, "B", DVec3::new(30.0, 0.0, 0.0));
        let mut c = Camera::default();
        c.fit(DVec3::new(0.0, 0.0, 0.0), DVec3::new(40.0, 10.0, 10.0));
        (scene, c)
    }

    /// The screen box round a cube, a few pixels out.
    fn around(c: &Camera, at: DVec3) -> ScreenBox {
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for k in 0..8 {
            let p =
                at + DVec3::new((k & 1) as f64, (k >> 1 & 1) as f64, (k >> 2 & 1) as f64) * 10.0;
            let (x, y) = c.project(p, W, H).unwrap();
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        ScreenBox::new((lo.0 - 4.0, lo.1 - 4.0), (hi.0 + 4.0, hi.1 + 4.0))
    }

    fn names(scene: &Scene, ids: &[PickId]) -> Vec<String> {
        ids.iter()
            .map(|id| {
                format!(
                    "{}.{}",
                    scene.name_for(id.slot).unwrap(),
                    id.element_name().map_or("".into(), |e| e.to_string())
                )
            })
            .collect()
    }

    /// A window round one cube takes the faces it shows, not those
    /// behind it, and nothing of the other cube.
    #[test]
    fn a_window_takes_the_faces_that_show_wholly_inside_it() {
        let (scene, c) = two_cubes();
        let rect = around(&c, DVec3::ZERO);
        let faces = box_pick(
            &scene,
            &c,
            W,
            H,
            rect,
            BoxMode::Window,
            PickKind::Face,
            &|_| true,
        );
        let mut got = names(&scene, &faces);
        got.sort();
        // isometric from +X, -Y, +Z: top, front and right show
        assert_eq!(got, ["A.Face1", "A.Face3", "A.Face6"]);
    }

    /// Crossing: a box over part of a cube takes what shows in it,
    /// though it reaches outside; a window of the same box, nothing.
    #[test]
    fn a_crossing_box_takes_what_it_touches() {
        let (scene, c) = two_cubes();
        // a small box at the middle of A's top face
        let (x, y) = c.project(DVec3::new(5.0, 5.0, 10.0), W, H).unwrap();
        let rect = ScreenBox::new((x - 3.0, y - 3.0), (x + 3.0, y + 3.0));
        let crossing = box_pick(
            &scene,
            &c,
            W,
            H,
            rect,
            BoxMode::Crossing,
            PickKind::Face,
            &|_| true,
        );
        assert_eq!(names(&scene, &crossing), ["A.Face1"]);
        let window = box_pick(
            &scene,
            &c,
            W,
            H,
            rect,
            BoxMode::Window,
            PickKind::Face,
            &|_| true,
        );
        assert!(window.is_empty(), "{window:?}");
        assert_eq!(
            BoxMode::of_drag((10.0, 10.0), (4.0, 20.0)),
            BoxMode::Crossing,
            "right to left"
        );
        assert_eq!(BoxMode::of_drag((10.0, 10.0), (40.0, 2.0)), BoxMode::Window);
    }

    /// Edges and vertices: those that show (nine of twelve edges, seven
    /// of eight corners from an isometric view); the hidden ones are not
    /// taken.
    #[test]
    fn edges_and_vertices_hidden_behind_faces_are_left() {
        let (scene, c) = two_cubes();
        let rect = around(&c, DVec3::ZERO);
        let edges = box_pick(
            &scene,
            &c,
            W,
            H,
            rect,
            BoxMode::Window,
            PickKind::Edge,
            &|_| true,
        );
        assert_eq!(edges.len(), 9, "{:?}", names(&scene, &edges));
        let corners = box_pick(
            &scene,
            &c,
            W,
            H,
            rect,
            BoxMode::Window,
            PickKind::Vertex,
            &|_| true,
        );
        assert_eq!(corners.len(), 7, "{:?}", names(&scene, &corners));
        // the hidden corner is the one at the back, bottom, away (0, 10, 0)
        let hidden = PickId::element(scene.objects[0].slot, ElementKind::Vertex, 3);
        assert!(!corners.contains(&hidden));
    }

    /// Whole objects (an assembly's components): a window round one takes
    /// it, one round both takes both, and a crossing box over a corner of
    /// one takes it.
    #[test]
    fn objects_by_window_and_crossing() {
        let (scene, c) = two_cubes();
        let slots: Vec<u16> = scene.objects.iter().map(|o| o.slot).collect();
        let a = around(&c, DVec3::ZERO);
        let got = box_pick(
            &scene,
            &c,
            W,
            H,
            a,
            BoxMode::Window,
            PickKind::Object,
            &|_| true,
        );
        assert_eq!(got, [PickId::object(slots[0])]);
        let b = around(&c, DVec3::new(30.0, 0.0, 0.0));
        let both = ScreenBox::new(a.min, b.max);
        let got = box_pick(
            &scene,
            &c,
            W,
            H,
            both,
            BoxMode::Window,
            PickKind::Object,
            &|_| true,
        );
        assert_eq!(got, [PickId::object(slots[0]), PickId::object(slots[1])]);
        let (x, y) = c.project(DVec3::new(35.0, 5.0, 10.0), W, H).unwrap();
        let corner = ScreenBox::new((x - 2.0, y - 2.0), (x + 60.0, y + 60.0));
        let got = box_pick(
            &scene,
            &c,
            W,
            H,
            corner,
            BoxMode::Crossing,
            PickKind::Object,
            &|_| true,
        );
        assert_eq!(got, [PickId::object(slots[1])]);
        let got = box_pick(
            &scene,
            &c,
            W,
            H,
            corner,
            BoxMode::Window,
            PickKind::Object,
            &|_| true,
        );
        assert!(got.is_empty());
    }

    /// What `takes` leaves out is neither taken nor hides: a lid over A,
    /// left out, lets A's top show through it.
    #[test]
    fn what_is_left_out_hides_nothing() {
        let (mut scene, c) = two_cubes();
        cube(&mut scene, "Lid", DVec3::new(0.0, 0.0, 10.5));
        let lid = scene.objects[2].slot;
        let mut rect = around(&c, DVec3::ZERO);
        rect.min.1 -= 200.0;
        let faces = box_pick(
            &scene,
            &c,
            W,
            H,
            rect,
            BoxMode::Window,
            PickKind::Face,
            &|id| id.slot != lid,
        );
        let got = names(&scene, &faces);
        assert!(got.contains(&"A.Face1".to_owned()), "{got:?}");
    }

    /// A box on a big part costs little: the runs outside
    /// it are not drawn. Within the click budget even in a debug build.
    #[test]
    fn a_box_over_many_cubes_stays_within_the_budget() {
        let mut scene = Scene::new();
        for i in 0..40 {
            for j in 0..40 {
                cube(
                    &mut scene,
                    &format!("C{i}_{j}"),
                    DVec3::new(i as f64 * 15.0, j as f64 * 15.0, 0.0),
                );
            }
        }
        let mut c = Camera::default();
        c.fit(DVec3::ZERO, DVec3::new(600.0, 600.0, 10.0));
        let start = std::time::Instant::now();
        let rect = ScreenBox::new((100.0, 100.0), (700.0, 500.0));
        let faces = box_pick(
            &scene,
            &c,
            W,
            H,
            rect,
            BoxMode::Crossing,
            PickKind::Face,
            &|_| true,
        );
        assert!(!faces.is_empty());
        let took = start.elapsed();
        assert!(took.as_millis() < 400, "{took:?}");
    }
}
