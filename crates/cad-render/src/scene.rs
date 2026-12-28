//! Scene description. The app builds this from document state and
//! tessellations; the renderer uploads what changed.

use crate::pick::{LAST_SLOT, PickId};
use cad_core::ids::{ElementKind, ObjectName};
use cad_protocol::attachments::{Shared, TessellatedShape};
use cad_theme::Rgba;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Weak};

/// GPU-ready mesh with a pick id per vertex. Built from a kernel tessellation
/// by [`MeshData::from_tessellation`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    /// The tessellation's own, where nothing of it is cut away: a mesh with
    /// bodies left out has all of its points too, and `indices` that name
    /// what is drawn ([`Self::without`]).
    pub positions: Shared<[f32; 3]>,
    pub normals: Shared<[f32; 3]>,
    /// Encoded `PickId` per vertex (vertices are not shared across faces).
    pub pick_ids: Shared<u32>,
    pub indices: Vec<u32>,
    pub edges: LineSet,
    pub vertices: Vec<([f32; 3], u32)>,
    pub bbox: [[f32; 3]; 2],
    /// Per vertex: which body (`group_bodies`) its face is part of, so a
    /// body draws in its own look.
    pub groups: Shared<u32>,
    /// What each group is: `Body::name`, or none (a shape no body holds).
    pub group_bodies: Vec<Option<ObjectName>>,
    /// Boxes round runs of the triangles, for casting rays at them
    /// (`raypick`), made when first cast: not part of what the mesh is.
    pub ray_index: crate::raypick::RayIndex,
    /// A box round each face, made when first asked (`face_boxes`): not
    /// part of what the mesh is either.
    pub face_boxes: crate::face_boxes::FaceBoxes,
    /// How each body lies in the wood it is made of, worked out when one is
    /// wood (`grain.rs`): not part of what the mesh is either.
    pub grain: crate::grain::Frames,
    /// A part's bodies in runs, each drawn from a GPU copy of its own
    /// that is kept while its bodies do not change;
    /// empty, the mesh is one run made again at every version. Anything
    /// that changes the arrays after they are made calls `unbatch`.
    pub batches: Vec<MeshBatch>,
}

/// A run of a part's bodies in its mesh (`MeshData::batches`): the
/// renderer keeps each run's GPU copy by `key`, so a change to one body
/// uploads its run only, not the whole part (a part of hundreds of bodies
/// took tens of milliseconds a change, the frame held).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshBatch {
    /// Its bodies' mesh keys, which of their faces are drawn and their
    /// groups less `bases`: the same key, the same GPU copy.
    pub key: u64,
    /// Its points, triangles (into `indices`) and edge segments.
    pub vertices: std::ops::Range<u32>,
    pub indices: std::ops::Range<u32>,
    pub segments: std::ops::Range<u32>,
    /// What its faces', edges' and vertices' indices and its groups count
    /// on from: the GPU copy holds them less these and the shader adds
    /// them back, so a body before it that gains a face moves its numbers
    /// without a new copy.
    pub bases: [u32; 4],
    /// One use of a body its sub-assembly uses again:
    /// every run of the same number is the same mesh, each where its matrix
    /// puts it, so the renderer draws them all from one GPU copy. The
    /// the temple's columns and capitals were 41.7 million triangles, more
    /// than a buffer may hold, of which 2.7 million were distinct.
    pub copy: Option<(u64, glam::DMat4)>,
}

/// About how many runs a part's bodies make (`MeshData::batches`): few
/// enough to draw at no cost, many enough that a change uploads a small
/// share of the part.
const BATCHES: usize = 32;
/// Points in a run at most, so a run of big bodies stays a small upload.
const BATCH_POINTS: u32 = 1 << 19;
/// The points a repeated body has at least to be a run of its own: a small
/// one costs less drawn again with its neighbours than by a call of its own.
const COPY_POINTS: u32 = 1 << 12;

/// Line segments with a pick id and colour each; edges, axes, grid and
/// sketch geometry. Drawn as screen-space quads `width_px` logical pixels
/// wide, anti-aliased.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineSet {
    /// Pairs of points, world coordinates.
    pub segments: Vec<[[f32; 3]; 2]>,
    /// Per segment; missing entries are 0 (not pickable).
    pub pick_ids: Vec<u32>,
    /// Per segment; missing entries use the theme's edge colour.
    pub colors: Vec<Rgba>,
    pub width_px: f32,
    /// Drawn over everything, never hidden by geometry (drag handles).
    pub on_top: bool,
    /// Gives way to the model: drawn only where no face is, in front of
    /// its plane or behind. The sketch grid: drawn over a face it reads as a
    /// moire and drowns the sketch.
    pub under_model: bool,
    /// Drawn only where the model is in front of it: what of a curve the
    /// model hides, there in its own (fainter) colour. A sketch shown seen
    /// through the model, so it reads as inside or behind.
    pub behind_model: bool,
    /// Shaded as a lit tube, darker towards its sides: lines that cross
    /// each other and the model stay apart and read in depth
    /// (streamlines).
    pub tube: bool,
    /// Per segment of a body's edges, world units: how far the segment and
    /// its body's faces can stray from the true ones as meshed (`Sags`, made
    /// by `MeshData::from_tessellation`).
    /// Where a face lies in front of the segment's centre line by more than
    /// this, the segment is hidden (`hidden_at_centre` in `scene.wgsl`).
    /// Missing entries: the depth test alone, with its pull of a few pixels.
    pub pulls: Vec<f32>,
}

impl LineSet {
    pub fn new(width_px: f32) -> Self {
        Self {
            width_px,
            ..Default::default()
        }
    }

    pub fn push(&mut self, a: [f32; 3], b: [f32; 3], color: Rgba) {
        self.segments.push([a, b]);
        self.colors.push(color);
        self.pick_ids.push(0);
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }
}

/// Triangles coloured per point: a value shown on a surface or a slice
/// (an extension's layers). Opaque, softly lit from the eye on
/// both sides, drawn after the bodies and before anything see-through.
/// `key` and `version` let the renderer keep the upload while nothing
/// changes (a new range bumps `version` with new colours).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataSurface {
    pub key: String,
    pub version: u64,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<Rgba>,
    pub indices: Vec<u32>,
}

impl DataSurface {
    /// Normals per point from the triangles around it (area-weighted),
    /// for a surface that comes without them.
    pub fn smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
        let mut n = vec![glam::Vec3::ZERO; positions.len()];
        for t in indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| i as usize);
            if a >= n.len() || b >= n.len() || c >= n.len() {
                continue;
            }
            let [pa, pb, pc] = [a, b, c].map(|i| glam::Vec3::from(positions[i]));
            let face = (pb - pa).cross(pc - pa);
            n[a] += face;
            n[b] += face;
            n[c] += face;
        }
        n.into_iter()
            .map(|v| v.normalize_or(glam::Vec3::Z).to_array())
            .collect()
    }
}

/// Translucent triangles drawn without writing depth (datum planes,
/// previews).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FillSet {
    pub triangles: Vec<[[f32; 3]; 3]>,
    pub color: Rgba,
    /// Drawn over everything, never hidden by geometry, as
    /// `LineSet::on_top`: the arrowheads of a sketch's dimensions drawn
    /// through the model with their lines.
    pub on_top: bool,
}

/// A picture laid flat in the model (a part's reference image): drawn see-through as `opacity` says, hidden by what is
/// in front of it, never picked.
#[derive(Clone, Debug)]
pub struct SceneImage {
    /// The image's own: where it lies and how see-through it is follow it
    /// from frame to frame.
    pub key: u64,
    /// New for each picture: the same key, the same pixels, uploaded once
    /// while the key stays, whichever images show it.
    pub picture: u64,
    pub pixels: std::sync::Arc<ImagePixels>,
    /// Its corners in the model: bottom-left, bottom-right, top-right,
    /// top-left as the picture is seen.
    pub corners: [[f32; 3]; 4],
    /// 1 hides what is behind it.
    pub opacity: f32,
}

/// A picture's pixels, RGBA8 as the screen shows them (sRGB, the target being
/// no sRGB one), top row first, with each smaller level
/// (half the size, down to a pixel) after the first, so a picture seen
/// small does not shimmer.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePixels {
    pub width: u32,
    pub height: u32,
    pub levels: Vec<Vec<u8>>,
}

impl ImagePixels {
    /// The largest side a picture is drawn at: a larger one is made
    /// smaller first, as a GPU takes no larger texture.
    pub const LARGEST: u32 = 4096;

    /// The pixels of a `width` x `height` RGBA8 picture, and its smaller
    /// levels, each a box average of the one before.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
            return None;
        }
        let mut levels = vec![rgba];
        let (mut w, mut h) = (width, height);
        while w > 1 || h > 1 {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            let src = levels.last().expect("one level at least");
            let mut out = vec![0u8; (nw * nh * 4) as usize];
            for y in 0..nh {
                for x in 0..nw {
                    let mut sum = [0u32; 4];
                    let mut n = 0;
                    for (sx, sy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (px, py) = ((2 * x + sx).min(w - 1), (2 * y + sy).min(h - 1));
                        let at = ((py * w + px) * 4) as usize;
                        for (k, s) in sum.iter_mut().enumerate() {
                            *s += u32::from(src[at + k]);
                        }
                        n += 1;
                    }
                    let at = ((y * nw + x) * 4) as usize;
                    for (k, s) in sum.iter().enumerate() {
                        out[at + k] = (s / n) as u8;
                    }
                }
            }
            levels.push(out);
            (w, h) = (nw, nh);
        }
        Some(Self {
            width,
            height,
            levels,
        })
    }
}

/// A fill kept on the GPU while its `key` stays (`Scene::kept_fills`):
/// many triangles, the same frame after frame, made and uploaded once,
/// not every frame as `Scene::fills` are (a running tool's picked
/// bodies lit, a part's worth of triangles: tens of megabytes a frame).
#[derive(Clone, Debug)]
pub struct KeptFill {
    /// New for each new fill: the same key, the same triangles.
    pub key: u64,
    pub fill: std::sync::Arc<FillSet>,
    /// Drawn after the first `at` of `Scene::fills`, before the rest, as
    /// one of them there would be.
    pub at: usize,
}

impl MeshData {
    pub fn from_tessellation(slot: u16, shape: &TessellatedShape) -> Self {
        Self::from_tessellation_hiding(slot, shape, &|_| false)
    }

    /// The mesh without the bodies `hidden` says (the Outliner's eye):
    /// their faces, edges and vertices are left out, so they neither show
    /// nor pick. A body's elements are told by its face ranges, and its
    /// edges and vertices by the per-body counts (`TessellateResult::bodies`).
    pub fn from_tessellation_hiding(
        slot: u16,
        shape: &TessellatedShape,
        hidden: &dyn Fn(&ObjectName) -> bool,
    ) -> Self {
        let bodies = &shape.result.bodies;
        let mut group_bodies: Vec<Option<ObjectName>> =
            bodies.iter().map(|b| b.body.clone()).collect();
        // a body's group by its name, the first listed (a search of the
        // list a face was a part of thousands of bodies squared)
        let mut group_of: HashMap<ObjectName, usize> = HashMap::new();
        for (i, b) in group_bodies.iter().enumerate() {
            if let Some(b) = b {
                group_of.entry(b.clone()).or_insert(i);
            }
        }
        // which body an edge or vertex index (1-based) is part of: the
        // first whose elements numbered so far reach it
        let ends = |count: fn(&cad_protocol::methods::shape::BodyElements) -> u32| {
            bodies
                .iter()
                .scan(0u32, |sum, b| {
                    *sum += count(b);
                    Some(*sum)
                })
                .collect::<Vec<u32>>()
        };
        let (edge_ends, vertex_ends) = (ends(|b| b.edges), ends(|b| b.vertices));
        let face_ends = ends(|b| b.faces);
        let owner = |index: u32, ends: &[u32]| {
            if index == 0 {
                return None;
            }
            let i = ends.partition_point(|&end| end < index);
            (i < ends.len()).then_some(i)
        };
        let left_out: Vec<bool> = bodies
            .iter()
            .map(|b| b.body.as_ref().is_some_and(hidden))
            .collect();
        let gone = |group: Option<usize>| group.is_some_and(|g| left_out.get(g) == Some(&true));
        // With bodies left out, only the points of what is left are kept: an
        // assembly's hundred components, each one body of the same part, held
        // the whole part's points a hundred times. `placed`:
        // where each point went, from 1; 0, not kept (zeroed memory is touched
        // only where it is written).
        let compact = left_out.contains(&true);
        let points = if compact { 0 } else { shape.positions.len() };
        let mut placed = vec![0u32; if compact { shape.positions.len() } else { 0 }];
        let (mut positions, mut normals) = (Vec::new(), Vec::new());
        let mut pick_ids = vec![PickId::object(slot).encode(); points];
        let mut groups = vec![0u32; points];
        let mut indices = Vec::with_capacity(if compact { 0 } else { shape.indices.len() });
        let mut sags = Sags::default();
        // where each face's and edge's share of `indices` and of the edge
        // segments starts, for the runs (`batches`)
        let mut face_out = Vec::with_capacity(shape.result.faces.len() + 1);
        let mut edge_out = Vec::with_capacity(shape.result.edges.len() + 1);
        // a body's faces come together: its group, and whether it is left
        // out, found once
        let mut last: Option<(&ObjectName, usize, bool)> = None;
        for face in &shape.result.faces {
            face_out.push(indices.len() as u32);
            let (group, out) = match &face.body {
                Some(b) => {
                    let (i, out) = match last {
                        Some((n, i, out)) if n == b => (i, out),
                        _ => {
                            let i = match group_of.get(b) {
                                Some(&i) => i,
                                None => {
                                    group_bodies.push(Some(b.clone()));
                                    group_of.insert(b.clone(), group_bodies.len() - 1);
                                    group_bodies.len() - 1
                                }
                            };
                            (i, hidden(b))
                        }
                    };
                    last = Some((b, i, out));
                    (Some(i), out)
                }
                None => (owner(face.element.index().unwrap_or(0), &face_ends), false),
            };
            if out || gone(group) {
                continue;
            }
            let id = PickId::element(slot, ElementKind::Face, face.element.index().unwrap_or(0))
                .encode();
            let range = face.start as usize..(face.start + face.count) as usize;
            let tris = shape.indices.get(range).unwrap_or(&[]);
            sags.triangles(group, tris, &shape.positions, &shape.normals);
            if compact {
                for &vi in tris {
                    let old = vi as usize;
                    let (Some(at), Some(p)) = (placed.get_mut(old), shape.positions.get(old))
                    else {
                        continue;
                    };
                    if *at == 0 {
                        positions.push(*p);
                        normals.push(shape.normals.get(old).copied().unwrap_or([0.0, 0.0, 1.0]));
                        pick_ids.push(id);
                        groups.push(group.unwrap_or(0) as u32);
                        *at = positions.len() as u32;
                    }
                    indices.push(*at - 1);
                }
                continue;
            }
            for &vi in tris {
                if let Some(p) = pick_ids.get_mut(vi as usize) {
                    *p = id;
                }
                if let (Some(g), Some(slot)) = (group, groups.get_mut(vi as usize)) {
                    *slot = g as u32;
                }
            }
            indices.extend_from_slice(tris);
        }
        face_out.push(indices.len() as u32);
        let mut edges = LineSet {
            width_px: 1.5,
            ..Default::default()
        };
        for edge in &shape.result.edges {
            edge_out.push(edges.segments.len() as u32);
            let index = edge.element.index().unwrap_or(0);
            let body = owner(index, &edge_ends);
            if gone(body) {
                continue;
            }
            let group = body.map(|i| {
                bodies[i]
                    .body
                    .as_ref()
                    .and_then(|b| group_of.get(b).copied())
                    .unwrap_or(i)
            });
            let id = PickId::element(slot, ElementKind::Edge, index).encode();
            let start = edge.start as usize;
            let end = (edge.start + edge.count) as usize;
            if let Some(points) = shape.edge_positions.get(start..end) {
                let pull = sags.pull(group, points);
                for pair in points.windows(2) {
                    edges.segments.push([pair[0], pair[1]]);
                    edges.pick_ids.push(id);
                    edges.pulls.push(pull);
                }
            }
        }
        edge_out.push(edges.segments.len() as u32);
        let batches = batches(slot, shape, &face_out, &edge_out, &indices, &groups);
        let vertices = shape
            .vertex_positions
            .iter()
            .enumerate()
            // (no point: there for a seam's sake, not to be picked)
            .filter(|(i, p)| p[0].is_finite() && !gone(owner(*i as u32 + 1, &vertex_ends)))
            .map(|(i, p)| {
                (
                    *p,
                    PickId::element(slot, ElementKind::Vertex, i as u32 + 1).encode(),
                )
            })
            .collect();
        let b = shape.result.bbox;
        // with faces left out, the box round what is drawn: a picture or a
        // fit framed round a hidden body sat what shows off to one side; else the shape's
        let hiding = indices.len() < shape.indices.len();
        let (positions, normals) = if compact {
            (positions.into(), normals.into())
        } else {
            (shape.positions.clone(), shape.normals.clone())
        };
        let mut mesh = Self {
            positions,
            normals,
            pick_ids: pick_ids.into(),
            indices,
            edges,
            vertices,
            bbox: [
                [b[0][0] as f32, b[0][1] as f32, b[0][2] as f32],
                [b[1][0] as f32, b[1][1] as f32, b[1][2] as f32],
            ],
            groups: groups.into(),
            group_bodies,
            ray_index: Default::default(),
            face_boxes: Default::default(),
            grain: Default::default(),
            batches,
        };
        if hiding && let Some(shown) = mesh.drawn_bbox() {
            mesh.bbox = shown;
        }
        mesh
    }

    /// This mesh, all of `shape`, with the bodies `hidden` says left out: its
    /// lists of points as they are, held by both, and only what names what is
    /// drawn made again. One column hidden in a sub-assembly of twenty
    /// million triangles copied all the rest of it corner by corner, 1.7 s
    /// with the window still.
    fn without(
        &self,
        slot: u16,
        shape: &TessellatedShape,
        hidden: &dyn Fn(&ObjectName) -> bool,
    ) -> Self {
        let bodies = &shape.result.bodies;
        let left_out: Vec<bool> = bodies
            .iter()
            .map(|b| b.body.as_ref().is_some_and(hidden))
            .collect();
        // whether an element (1-based) is of a body left out: the first body
        // whose elements numbered so far reach it
        let ends = |count: fn(&cad_protocol::methods::shape::BodyElements) -> u32| {
            let mut sum = 0u32;
            bodies
                .iter()
                .map(|b| {
                    sum += count(b);
                    sum
                })
                .collect::<Vec<u32>>()
        };
        let (face_ends, edge_ends, vertex_ends) =
            (ends(|b| b.faces), ends(|b| b.edges), ends(|b| b.vertices));
        let gone = |index: u32, ends: &[u32]| {
            index > 0 && left_out.get(ends.partition_point(|&end| end < index)) == Some(&true)
        };
        // what is kept, in runs of what comes together, and where each
        // element's share starts once the rest is gone
        let mut faces = Kept::default();
        let mut last: Option<(&ObjectName, bool)> = None;
        for face in &shape.result.faces {
            let out = match &face.body {
                Some(b) => match last {
                    Some((n, out)) if n == b => out,
                    _ => {
                        let out = hidden(b);
                        last = Some((b, out));
                        out
                    }
                },
                None => gone(face.element.index().unwrap_or(0), &face_ends),
            };
            let range = face.start as usize..(face.start + face.count) as usize;
            faces.next(shape.indices.get(range).map_or(0, <[u32]>::len), !out);
        }
        let mut edges = Kept::default();
        for edge in &shape.result.edges {
            let range = edge.start as usize..(edge.start + edge.count) as usize;
            let n = shape.edge_positions.get(range).map_or(0, <[_]>::len);
            let out = gone(edge.element.index().unwrap_or(0), &edge_ends);
            edges.next(n.saturating_sub(1), !out);
        }
        let indices = faces.of(&self.indices);
        let batches = batches(
            slot,
            shape,
            &faces.starts(),
            &edges.starts(),
            &indices,
            &self.groups,
        );
        let mut mesh = Self {
            positions: self.positions.clone(),
            normals: self.normals.clone(),
            pick_ids: self.pick_ids.clone(),
            indices,
            edges: LineSet {
                segments: edges.of(&self.edges.segments),
                pick_ids: edges.of(&self.edges.pick_ids),
                pulls: edges.of(&self.edges.pulls),
                width_px: self.edges.width_px,
                ..Default::default()
            },
            vertices: self
                .vertices
                .iter()
                .filter(|(_, id)| !gone(id & crate::pick::INDEX_MASK, &vertex_ends))
                .copied()
                .collect(),
            bbox: self.bbox,
            groups: self.groups.clone(),
            group_bodies: self.group_bodies.clone(),
            ray_index: Default::default(),
            face_boxes: self.face_boxes.clone(),
            grain: self.grain.clone(),
            batches,
        };
        let tris: Vec<_> = faces.kept.iter().map(|r| r.start / 3..r.end / 3).collect();
        mesh.ray_index = self.ray_index.kept(self, &mesh, &tris, &edges.kept);
        if mesh.indices.len() < self.indices.len()
            && let Some(shown) = mesh.ray_index.drawn_bbox(&mesh)
        {
            mesh.bbox = shown;
        }
        mesh
    }

    /// The box round what the mesh draws: its triangles' points, its edges
    /// and its vertices; none when it draws nothing.
    fn drawn_bbox(&self) -> Option<[[f32; 3]; 2]> {
        let points = self
            .indices
            .iter()
            .filter_map(|&i| self.positions.get(i as usize))
            .chain(self.edges.segments.iter().flatten())
            .chain(self.vertices.iter().map(|(p, _)| p));
        let mut bbox = [[f32::MAX; 3], [f32::MIN; 3]];
        for p in points {
            for k in 0..3 {
                bbox[0][k] = bbox[0][k].min(p[k]);
                bbox[1][k] = bbox[1][k].max(p[k]);
            }
        }
        (bbox[0][0] <= bbox[1][0]).then_some(bbox)
    }

    /// The arrays are to change after they were made (pick ids or
    /// colours set over them): the mesh is one run again, uploaded whole,
    /// so no GPU copy made from them as they were is drawn.
    pub fn unbatch(&mut self) {
        self.batches.clear();
    }

    /// Each named body of `shape` alone, its own points only (what
    /// `from_tessellation_hiding` hiding the others then `compact` make
    /// of it), all in one pass over the shape: cut one at a time, each
    /// body read the whole part's mesh, seconds on the UI thread for a
    /// part of many bodies (an extension's tab opening on a real
    /// aircraft). Picks as nothing (0): the caller says how
    /// each picks. A face, edge or vertex no named body holds is in all.
    pub fn bodies(shape: &TessellatedShape) -> Vec<(ObjectName, Self)> {
        Self::bodies_where(shape, &|_| true)
    }

    /// The same for the named bodies `keep` says only, in the same one
    /// pass: what a Move/Copy has picked, cut once each (cut a body at a time it was seconds for a part's worth).
    pub fn bodies_where(
        shape: &TessellatedShape,
        keep: &dyn Fn(&ObjectName) -> bool,
    ) -> Vec<(ObjectName, Self)> {
        enum To {
            One(usize),
            All,
            None,
        }
        /// What a listed body is to the cut.
        #[derive(Clone, Copy)]
        enum Listed {
            Kept(usize),
            Left,
            Unnamed,
        }
        let bodies = &shape.result.bodies;
        let mut out: Vec<(ObjectName, Self)> = Vec::new();
        let mut index: HashMap<ObjectName, usize> = HashMap::new();
        // each listed body's mesh, by its place in `bodies`
        let listed: Vec<Listed> = bodies
            .iter()
            .map(|b| match &b.body {
                Some(n) if keep(n) => Listed::Kept(*index.entry(n.clone()).or_insert_with(|| {
                    out.push((n.clone(), Self::default()));
                    out.len() - 1
                })),
                Some(_) => Listed::Left,
                None => Listed::Unnamed,
            })
            .collect();
        let mut group_bodies: Vec<Option<ObjectName>> =
            bodies.iter().map(|b| b.body.clone()).collect();
        let mut group_of: HashMap<ObjectName, usize> = HashMap::new();
        for (i, g) in group_bodies.iter().enumerate() {
            if let Some(g) = g {
                group_of.entry(g.clone()).or_insert(i);
            }
        }
        // which listed body an edge or vertex index (1-based) is part of,
        // by the per-body counts (`TessellateResult::bodies`)
        let ends = |count: fn(&cad_protocol::methods::shape::BodyElements) -> u32| {
            bodies
                .iter()
                .scan(0u32, |n, b| {
                    *n += count(b);
                    Some(*n)
                })
                .collect::<Vec<u32>>()
        };
        let (face_ends, edge_ends, vertex_ends) =
            (ends(|b| b.faces), ends(|b| b.edges), ends(|b| b.vertices));
        let owner = |ends: &[u32], i: u32| -> Option<usize> {
            let k = ends.partition_point(|&e| e < i);
            (i >= 1 && k < ends.len()).then_some(k)
        };
        let to = |group: Option<usize>| match group.and_then(|g| listed.get(g)) {
            Some(Listed::Kept(i)) => To::One(*i),
            Some(Listed::Left) => To::None,
            _ => To::All,
        };
        // a point's place in the mesh it went to last (mesh + 1, place)
        let mut placed = vec![(0u32, 0u32); shape.positions.len()];
        let mut add = |m: usize, mesh: &mut Self, tris: &[u32], group: u32| {
            for &vi in tris {
                let old = vi as usize;
                let Some(at) = placed.get_mut(old) else {
                    continue;
                };
                if at.0 != m as u32 + 1 {
                    *at = (m as u32 + 1, mesh.positions.len() as u32);
                    mesh.positions
                        .push(shape.positions.get(old).copied().unwrap_or_default());
                    mesh.normals
                        .push(shape.normals.get(old).copied().unwrap_or([0.0, 0.0, 1.0]));
                    mesh.pick_ids.push(0);
                    mesh.groups.push(group);
                }
                mesh.indices.push(at.1);
            }
        };
        // how far each body's mesh strays, for its edges' pulls, as
        // `from_tessellation_hiding` works them out
        let mut sags = Sags::default();
        // a body's faces come together: its group and mesh found once
        let mut last: Option<(&ObjectName, usize, Option<usize>)> = None;
        for face in &shape.result.faces {
            let (group, target) = match &face.body {
                Some(b) => {
                    let (g, i) = match last {
                        Some((n, g, i)) if n == b => (g, i),
                        _ => {
                            let g = match group_of.get(b) {
                                Some(g) => *g,
                                None => {
                                    group_bodies.push(Some(b.clone()));
                                    group_of.insert(b.clone(), group_bodies.len() - 1);
                                    group_bodies.len() - 1
                                }
                            };
                            let i = index.get(b).copied();
                            last = Some((b, g, i));
                            (g, i)
                        }
                    };
                    (Some(g), i.map_or(To::None, To::One))
                }
                None => {
                    let g = owner(&face_ends, face.element.index().unwrap_or(0));
                    (g, to(g))
                }
            };
            let range = face.start as usize..(face.start + face.count) as usize;
            let tris = shape.indices.get(range).unwrap_or(&[]);
            let g = group.unwrap_or(0) as u32;
            if !matches!(target, To::None) {
                sags.triangles(group, tris, &shape.positions, &shape.normals);
            }
            match target {
                To::One(i) => add(i, &mut out[i].1, tris, g),
                To::All => {
                    for (i, (_, mesh)) in out.iter_mut().enumerate() {
                        add(i, mesh, tris, g);
                    }
                }
                To::None => {}
            }
        }
        for edge in &shape.result.edges {
            let start = edge.start as usize;
            let end = (edge.start + edge.count) as usize;
            let Some(points) = shape.edge_positions.get(start..end) else {
                continue;
            };
            let body = owner(&edge_ends, edge.element.index().unwrap_or(0));
            let meshes = match to(body) {
                To::One(i) => &mut out[i..=i],
                To::All => &mut out[..],
                To::None => continue,
            };
            let group = body.map(|i| {
                bodies[i]
                    .body
                    .as_ref()
                    .and_then(|b| group_of.get(b).copied())
                    .unwrap_or(i)
            });
            let pull = sags.pull(group, points);
            for (_, mesh) in meshes {
                for pair in points.windows(2) {
                    mesh.edges.segments.push([pair[0], pair[1]]);
                    mesh.edges.pick_ids.push(0);
                    mesh.edges.pulls.push(pull);
                }
            }
        }
        for (v, p) in shape.vertex_positions.iter().enumerate() {
            if !p[0].is_finite() {
                continue;
            }
            let meshes = match to(owner(&vertex_ends, v as u32 + 1)) {
                To::One(i) => &mut out[i..=i],
                To::All => &mut out[..],
                To::None => &mut out[..0],
            };
            for (_, mesh) in meshes {
                mesh.vertices.push((*p, 0));
            }
        }
        let b = shape.result.bbox;
        let whole = [
            [b[0][0] as f32, b[0][1] as f32, b[0][2] as f32],
            [b[1][0] as f32, b[1][1] as f32, b[1][2] as f32],
        ];
        for (_, mesh) in &mut out {
            mesh.edges.width_px = 1.5;
            mesh.group_bodies = group_bodies.clone();
            mesh.bbox = mesh.own_bbox().unwrap_or(whole);
        }
        out
    }

    /// Every point in one group, `body`'s: a body cut out of a part and
    /// drawn as an object of its own (a Move/Copy's bodies drawn moved)
    /// has one look to work out each frame, not one for each of the part's
    /// bodies.
    pub fn one_group(&mut self, body: &ObjectName) {
        self.unbatch();
        self.groups.fill(0);
        self.group_bodies = vec![Some(body.clone())];
    }

    /// The box round the mesh's points, edges and vertices; none when it
    /// has none.
    fn own_bbox(&self) -> Option<[[f32; 3]; 2]> {
        let points = self
            .positions
            .iter()
            .chain(self.edges.segments.iter().flatten())
            .chain(self.vertices.iter().map(|(p, _)| p));
        let mut bbox = [[f32::MAX; 3], [f32::MIN; 3]];
        for p in points {
            for k in 0..3 {
                bbox[0][k] = bbox[0][k].min(p[k]);
                bbox[1][k] = bbox[1][k].max(p[k]);
            }
        }
        (bbox[0][0] <= bbox[1][0]).then_some(bbox)
    }

    /// One body of `shape` alone, its own points only, picking as nothing:
    /// a body drawn where it is not yet (a Move/Copy's preview). Empty when the shape has no such body.
    pub fn body_only(shape: &TessellatedShape, body: &ObjectName) -> Self {
        let mut mesh = Self::from_tessellation_hiding(0, shape, &|b| b != body);
        mesh.compact();
        mesh.pick_ids.fill(crate::pick::BACKGROUND);
        mesh.edges.pick_ids.fill(crate::pick::BACKGROUND);
        mesh.vertices.clear();
        mesh
    }

    /// Keeps only the points the triangles use, renumbered, and the box
    /// round what is left: a body cut out of a part's mesh holds its own
    /// points, not the whole part's.
    fn compact(&mut self) {
        self.unbatch();
        let mut map = vec![u32::MAX; self.positions.len()];
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut pick_ids = Vec::new();
        let mut groups = Vec::new();
        for i in &mut self.indices {
            let old = *i as usize;
            if map[old] == u32::MAX {
                map[old] = positions.len() as u32;
                positions.push(self.positions[old]);
                normals.push(self.normals.get(old).copied().unwrap_or([0.0, 0.0, 1.0]));
                pick_ids.push(self.pick_ids.get(old).copied().unwrap_or(0));
                groups.push(self.groups.get(old).copied().unwrap_or(0));
            }
            *i = map[old];
        }
        self.positions = positions.into();
        self.normals = normals.into();
        self.pick_ids = pick_ids.into();
        self.groups = groups.into();
        if let Some(bbox) = self.own_bbox() {
            self.bbox = bbox;
        }
    }
}

/// How far a body's mesh strays from its true faces and edges, read off
/// the mesh itself: a body's edges are tested against the faces at their
/// centre lines no tighter than the two can disagree ([`LineSet::pulls`]).
/// The engine meshes a big body coarser (`Fineness::PER_SIZE`: a hull 30 m
/// long a few millimetres off its surface) and draws its edges on points of
/// their own, so an edge can lie that far behind its own faces; a small
/// body's stray a twentieth of a millimetre.
///
/// A chord across a curve strays from it by its length times the turn
/// across it, over eight (a circle's sag is L²/8R, its turn L/R). A facet's
/// side turns as its corners' normals (the surface's own, from the engine)
/// differ along it: their difference taken along the side, times its
/// length, over eight, which is L²/8R on a circle and nothing along a
/// straight line, however long (a hull's facets run metres along it). An
/// edge's turn is told by the angles of its polyline.
#[derive(Default)]
struct Sags {
    /// Per group (`MeshData::groups`): its facets' worst, as (8 × sag)².
    each: Vec<f32>,
    /// What no body holds (a feature's shape), all together.
    loose: f32,
}

/// The most a turn counts as, a chord of the unit circle squared (about
/// 35°): coarse meshes turn less than this from one point to the next; a
/// corner in an edge's polyline, or a normal the engine could not work out,
/// would otherwise make a whole body's edges as loose as its longest chord.
const TURN_MOST: f32 = 0.36;

/// A quarter more than the sags add up to: a facet strays more inside than
/// along its sides, and an edge's chords next to halved ones turn less at
/// their joints than across themselves.
const SAG_MARGIN: f32 = 1.25;

/// One facet in this many is measured ([`Sags::triangles`]).
const FACETS_EVERY: usize = 3;

impl Sags {
    fn triangles(
        &mut self,
        group: Option<usize>,
        tris: &[u32],
        positions: &[[f32; 3]],
        normals: &[[f32; 3]],
    ) {
        let sub = |a: &[f32; 3], b: &[f32; 3]| [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let mut worst = 0.0f32;
        // every third facet: a face's facets change size gradually, so the
        // worst of a third of them is about the worst of all, at a third of
        // the time (a part of millions of triangles: tens of milliseconds)
        for t in tris.chunks_exact(3).step_by(FACETS_EVERY) {
            let [i, j, k] = [t[0] as usize, t[1] as usize, t[2] as usize];
            let (Some(a), Some(b), Some(c)) =
                (positions.get(i), positions.get(j), positions.get(k))
            else {
                continue;
            };
            let (Some(na), Some(nb), Some(nc)) = (normals.get(i), normals.get(j), normals.get(k))
            else {
                continue;
            };
            for (p, q, m, n) in [(a, b, na, nb), (b, c, nb, nc), (c, a, nc, na)] {
                let side = sub(p, q);
                let along = dot(&sub(m, n), &side);
                worst = worst.max((along * along).min(TURN_MOST * dot(&side, &side)));
            }
        }
        let Some(g) = group else {
            self.loose = self.loose.max(worst);
            return;
        };
        if self.each.len() <= g {
            self.each.resize(g + 1, 0.0);
        }
        self.each[g] = self.each[g].max(worst);
    }

    /// How far an edge drawn through `points` may lie behind its body's
    /// faces, world units: its own chords and the facets can stray to
    /// opposite sides. An edge on another body's face (a frame against the
    /// inside of a hull's skin) is held to its own body's alone: where that
    /// face is coarser and hollow towards the eye, its facets stand in front
    /// of the edge in places, and the edge shows in pieces. Allowing for the
    /// other body's facets too would show structure that close behind a skin
    /// through it, which is what this is for.
    fn pull(&self, group: Option<usize>, points: &[[f32; 3]]) -> f32 {
        let mut worst = 0.0f32;
        for w in points.windows(3) {
            let u = [0, 1, 2].map(|k| w[1][k] - w[0][k]);
            let v = [0, 1, 2].map(|k| w[2][k] - w[1][k]);
            let (lu, lv) = (dot(&u, &u), dot(&v, &v));
            if !(lu > 0.0 && lv > 0.0) {
                continue;
            }
            // the turn between the two chords, as a chord of the unit circle
            let turn = (2.0 - 2.0 * dot(&u, &v) / (lu * lv).sqrt()).clamp(0.0, TURN_MOST);
            worst = worst.max(lu.max(lv) * turn);
        }
        let faces = match group {
            Some(g) => self.each.get(g).copied().unwrap_or_default(),
            None => self.loose,
        };
        SAG_MARGIN * (faces.sqrt() + worst.sqrt()) / 8.0
    }
}

fn dot(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// What of a list is kept as elements of it are left out
/// ([`MeshData::without`]).
#[derive(Default)]
struct Kept {
    /// Runs of the whole list, those that meet made one.
    kept: Vec<std::ops::Range<usize>>,
    /// Where each element's share starts in what is kept.
    out: Vec<u32>,
    /// How far through the whole list, and through what is kept.
    at: usize,
    len: usize,
}

impl Kept {
    /// The next element's share, `n` long.
    fn next(&mut self, n: usize, keep: bool) {
        self.out.push(self.len as u32);
        let run = self.at..self.at + n;
        self.at = run.end;
        if !keep || n == 0 {
            return;
        }
        self.len += n;
        match self.kept.last_mut() {
            Some(last) if last.end == run.start => last.end = run.end,
            _ => self.kept.push(run),
        }
    }

    /// Where each element's share starts, and where the last ends.
    fn starts(&self) -> Vec<u32> {
        let mut out = self.out.clone();
        out.push(self.len as u32);
        out
    }

    fn of<T: Copy>(&self, list: &[T]) -> Vec<T> {
        let mut out = Vec::with_capacity(self.len);
        for r in &self.kept {
            out.extend_from_slice(list.get(r.clone()).unwrap_or(&[]));
        }
        out
    }
}

/// A shape sent as pieces (`TessellateResult::pieces`, a body each) in
/// runs of about `pieces / BATCHES` bodies. A run ends after a piece by
/// its key alone (or when it holds `BATCH_POINTS`), so a body added,
/// removed or changed moves no other run's ends: the runs before and
/// after it are the ones the GPU has. `face_out` and `edge_out`: where
/// each face's share of `indices` and each edge's segments start, and
/// where the last ends. None for a shape not sent as pieces.
fn batches(
    slot: u16,
    shape: &TessellatedShape,
    face_out: &[u32],
    edge_out: &[u32],
    indices: &[u32],
    groups: &[u32],
) -> Vec<MeshBatch> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let pieces = &shape.result.pieces;
    let faces = &shape.result.faces;
    let count = |k: usize| pieces.iter().map(|p| p.counts[k] as usize).sum::<usize>();
    if pieces.is_empty()
        || count(0) != faces.len()
        || count(1) != shape.result.edges.len()
        || count(2) != shape.vertex_positions.len()
        || face_out.len() != faces.len() + 1
        || edge_out.len() != shape.result.edges.len() + 1
    {
        return Vec::new();
    }
    let every = (pieces.len() / BATCHES).next_power_of_two() as u64;
    let hash = |key: &str| {
        let mut h = DefaultHasher::new();
        key.hash(&mut h);
        h.finish()
    };
    // a body used again, and big enough to be drawn from one copy
    let mut uses: HashMap<&str, u32> = HashMap::new();
    for p in pieces.iter().filter(|p| p.at.is_some()) {
        *uses.entry(&p.key).or_default() += 1;
    }
    let mut copied = vec![false; pieces.len()];
    // each run's pieces, ended by key or by size
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    let (mut start, mut points, mut face) = (0usize, 0u32, 0usize);
    for (i, p) in pieces.iter().enumerate() {
        let own: u32 = faces[face..face + p.counts[0] as usize]
            .iter()
            .map(|f| f.count)
            .sum();
        face += p.counts[0] as usize;
        copied[i] = own >= COPY_POINTS && uses.get(p.key.as_str()).is_some_and(|n| *n > 1);
        if i > start && (copied[i] || points + own > BATCH_POINTS) {
            runs.push(start..i);
            (start, points) = (i, 0);
        }
        if copied[i] {
            runs.push(i..i + 1);
            (start, points) = (i + 1, 0);
            continue;
        }
        points += own;
        if hash(&p.key) % every == 0 {
            runs.push(start..i + 1);
            (start, points) = (i + 1, 0);
        }
    }
    if start < pieces.len() {
        runs.push(start..pieces.len());
    }
    // where each piece's faces, edges and vertices start (0-based)
    let firsts = |k: usize| {
        let mut at = Vec::with_capacity(pieces.len() + 1);
        let mut n = 0u32;
        for p in pieces {
            at.push(n);
            n += p.counts[k];
        }
        at.push(n);
        at
    };
    let (face_at, edge_at, vertex_at) = (firsts(0), firsts(1), firsts(2));
    runs.into_iter()
        .filter_map(|run| {
            let (fa, fb) = (face_at[run.start] as usize, face_at[run.end] as usize);
            let (ea, eb) = (edge_at[run.start] as usize, edge_at[run.end] as usize);
            // all of it left out: nothing to draw, nor to keep
            if face_out[fa] == face_out[fb] && edge_out[ea] == edge_out[eb] {
                return None;
            }
            let tris = face_out[fa]..face_out[fb];
            let segments = edge_out[ea]..edge_out[eb];
            let used = &indices[tris.start as usize..tris.end as usize];
            // the points they use: a piece's are together, its faces' corners
            // sharing them, so the last corner need not be the last point
            let vertices = match (used.iter().min(), used.iter().max()) {
                (Some(&lo), Some(&hi)) => lo..hi + 1,
                _ => 0..0,
            };
            let group = used
                .first()
                .and_then(|&v| groups.get(v as usize))
                .copied()
                .unwrap_or(0);
            let mut h = DefaultHasher::new();
            slot.hash(&mut h);
            for p in &pieces[run.clone()] {
                p.key.hash(&mut h);
                p.at.map(|at| at.map(f64::to_bits)).hash(&mut h);
            }
            // what a copy is of: the mesh and what of it is drawn, wherever
            // it sits
            let mut what = DefaultHasher::new();
            pieces[run.start].key.hash(&mut what);
            // which faces and edges are drawn (a hidden body's are not),
            // and the faces' groups as the GPU copy holds them
            for i in fa..fb {
                let drawn = &indices[face_out[i] as usize..face_out[i + 1] as usize];
                let g = drawn.first().and_then(|&v| groups.get(v as usize));
                (drawn.len(), g.map(|g| g.wrapping_sub(group))).hash(&mut h);
                drawn.len().hash(&mut what);
            }
            for i in ea..eb {
                (edge_out[i + 1] - edge_out[i]).hash(&mut h);
                (edge_out[i + 1] - edge_out[i]).hash(&mut what);
            }
            let copy = pieces[run.start]
                .at
                .filter(|_| copied[run.start])
                .map(|m| (what.finish(), matrix_of(&m)));
            Some(MeshBatch {
                key: h.finish(),
                vertices,
                indices: tris,
                segments,
                bases: [fa as u32, ea as u32, vertex_at[run.start], group],
                copy,
            })
        })
        .collect()
}

/// A rigid motion's three rows of four, as the protocol has them.
fn matrix_of(m: &[f64; 12]) -> glam::DMat4 {
    glam::DMat4::from_cols_array(&[
        m[0], m[4], m[8], 0.0, //
        m[1], m[5], m[9], 0.0, //
        m[2], m[6], m[10], 0.0, //
        m[3], m[7], m[11], 1.0,
    ])
}

/// What starts the names of the components drawn around a part edited in
/// the context of an assembly: see-through, never picked,
/// and left out of a fit ([`Scene::bounds`]) though not of the view's depth.
pub const CONTEXT_PREFIX: &str = "context:";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Highlight {
    #[default]
    None,
    /// Lit whole as hovered: every face and edge of it in the preselection
    /// colours (an assembly's component pointed at in the tree).
    Preselected,
    Selected,
    RolledBack,
    Error,
    /// See-through, drawn after the rest (what a running extrude adds).
    Preview,
    /// A preview's fainter kin: what an extension's view leaves out (a
    /// body not in a flow study), there to see and pick, barely.
    Ghost,
    /// A ghost whose edges are faint too: what is beside the two a pair shown
    /// is of, however much of it there is (Interference Analysis).
    Aside,
    /// What a running cut takes away: see-through as a
    /// preview where nothing is in front of it, and fainter through what
    /// hides it (a slot inside the part), so it reads from any view.
    /// Nothing to pick.
    Removed,
    /// What a running tool makes, shown in place of the part it changes (a
    /// flange's, which would overlap that part and hide in it): drawn as a
    /// part is. Its clicks go to the part as it was, there and not drawn
    /// (`RenderObject::pick_only`).
    InPlace,
}

#[derive(Clone, Debug)]
pub struct RenderObject {
    pub name: ObjectName,
    pub slot: u16,
    pub visible: bool,
    /// Not drawn (`visible` is false) but still there to click: the part as it
    /// was, under what a tool shows in its place (`Highlight::InPlace`), its
    /// edges and faces what the tool's picks are named on. What lights on it
    /// is the app's to draw.
    pub pick_only: bool,
    /// Drawn faint and see-through, and nothing of it picks: clicks, the
    /// hover and picks go through it to what is behind it or inside it (an
    /// assembly's component made transparent to work on what it hides). It hides nothing, casts no shadow and takes no part
    /// in ambient occlusion.
    pub see_through: bool,
    /// A see-through preview's edges faint, as an `Aside`'s are: all of a
    /// big component's show at once, those inside it too, and in full they
    /// were a tangle over what it is put down by.
    pub faint_edges: bool,
    pub highlight: Highlight,
    /// Lit as a body is, in the view's look, though its mesh says no bodies:
    /// a tool's own surface in zebra stripes.
    pub lit_as_body: bool,
    /// Per-object colour override (face). `None` uses the theme's face colour.
    pub color: Option<Rgba>,
    /// In that colour whatever its bodies are made of and whatever the view's
    /// look is: the two components of an interference, told apart by it.
    pub painted: bool,
    /// Per body group (`mesh.group_bodies`): its material's or finish's
    /// look, drawn when the scene renders materials; none draws in the
    /// modelling look.
    pub group_looks: Vec<Option<crate::looks::LookParams>>,
    /// Faces with a look of their own over their body's (a face's finish): each face's number in the mesh's pick ids
    /// (`Face12` is 12), sorted, without repeats, and its look. Per object,
    /// so instances of one shared mesh differ.
    pub face_looks: Vec<(u32, crate::looks::LookParams)>,
    /// Per body group: a solid, whose inside a section view fills (a
    /// surface's back shows as it is).
    pub group_solid: Vec<bool>,
    /// A section's own cut faces: on its plane, so never
    /// cut away by it.
    pub uncut: bool,
    /// Column-major 4x4 model matrix.
    pub transform: [[f32; 4]; 4],
    /// Draws a mesh shared with other objects (instances of one part in an
    /// assembly): its key and generation. The GPU keeps one copy;
    /// each object's pick ids take its own slot.
    pub shared: Option<(String, u64)>,
    /// Its mesh, one for all the objects that draw the same
    /// (`Scene::upsert_shared`, a picture's scene): its ids may carry
    /// another slot, so they are read through [`Self::id`] and
    /// [`Self::pick`]. Changed by `Arc::make_mut`, which leaves the others'.
    pub mesh: Arc<MeshData>,
    /// Bumped whenever `mesh` changes so the renderer re-uploads.
    pub mesh_version: u64,
}

impl RenderObject {
    /// `raw`, one of its mesh's pick ids, as its own: in its slot, as the
    /// shader has it, whatever slot the mesh's ids carry.
    pub fn id(&self, raw: u32) -> u32 {
        PickId::in_slot(raw, self.slot)
    }

    /// What `raw`, one of its mesh's pick ids, names of it.
    pub fn pick(&self, raw: u32) -> Option<PickId> {
        PickId::decode(self.id(raw))
    }
}

/// The tessellation an object was made from.
struct Source {
    shape: Arc<TessellatedShape>,
    /// Other objects may be made from it too (`Scene::upsert_shared`): its
    /// mesh is one for them all.
    shared: bool,
}

/// The meshes made of tessellations that objects share, so one is made once
/// for them all (an assembly's components of one part kept two whole copies
/// each). Held weakly: a mesh goes with the last object
/// drawing it, and one changed in place (`Arc::make_mut`) is no longer the
/// tessellation's and is not found here.
#[derive(Default)]
struct SharedMeshes(Vec<SharedMesh>);

struct SharedMesh {
    /// Keeps its address from becoming another's while this is here.
    of: Weak<TessellatedShape>,
    hidden: BTreeSet<ObjectName>,
    mesh: Weak<MeshData>,
    /// The mesh with nothing left out, which it holds the points of: kept
    /// for the next one with something else left out.
    _whole: Option<Arc<MeshData>>,
}

impl SharedMeshes {
    /// The slot a shared mesh's ids carry: the last, so an id read without
    /// its object's slot names nothing rather than another component.
    const SLOT: u16 = LAST_SLOT;

    /// The mesh of `shape` without `hidden`: the one objects draw already,
    /// else one made now.
    fn of(&mut self, shape: &Arc<TessellatedShape>, hidden: BTreeSet<ObjectName>) -> Arc<MeshData> {
        self.0.retain(|m| m.mesh.strong_count() > 0);
        let there = self
            .0
            .iter()
            .filter(|m| std::ptr::eq(m.of.as_ptr(), Arc::as_ptr(shape)) && m.hidden == hidden)
            .find_map(|m| m.mesh.upgrade());
        if let Some(mesh) = there {
            return mesh;
        }
        let whole = (!hidden.is_empty()).then(|| self.of(shape, BTreeSet::new()));
        let mesh = Arc::new(match &whole {
            Some(whole) => whole.without(Self::SLOT, shape, &|b| hidden.contains(b)),
            None => MeshData::from_tessellation(Self::SLOT, shape),
        });
        self.0.push(SharedMesh {
            _whole: whole,
            of: Arc::downgrade(shape),
            hidden,
            mesh: Arc::downgrade(&mesh),
        });
        mesh
    }
}

/// The points a fit goes by, at most, and those a big mesh keeps for it.
const SAMPLES: usize = 50_000;

/// A tessellation with the mesh objects sharing it draw, what rays are cast
/// at and what a fit goes by, made before the scene has it: off the thread
/// that draws, which twenty million triangles held half a second as they came
/// and again at the first hover.
pub struct Ready {
    pub shape: Arc<TessellatedShape>,
    mesh: Arc<MeshData>,
}

impl Ready {
    pub fn of(shape: TessellatedShape) -> Self {
        let mesh = MeshData::from_tessellation(SharedMeshes::SLOT, &shape);
        mesh.ray_index.ids(&mesh, |_| ());
        // where each face is: a hover's label, Zoom to Selection
        mesh.face_boxes.of(&mesh);
        if mesh.indices.len() > SAMPLES {
            mesh.ray_index.samples(&mesh, SAMPLES, |_| ());
        }
        Self {
            shape: Arc::new(shape),
            mesh: Arc::new(mesh),
        }
    }
}

/// Which scene a renderer last drew: every document and
/// extension tab has its own, and their objects' names and mesh versions
/// repeat (every part's object is `Part`, at the same version after the
/// same refreshes), so the GPU's copies are only good for the scene they
/// were made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneId(u64);

impl Default for SceneId {
    /// A new number for each scene made.
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

/// What of the lit shows through whatever is in front of it: what was picked
/// or pointed at in a list (an assembly's mate or component in the tree) may
/// be buried in the model, where nothing of it would be seen. What the pointer is on in the view is in front as it
/// is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Through {
    /// `Scene::selected`.
    pub selected: bool,
    /// Everything lit as hovered, `Highlight::Preselected` objects and
    /// `Scene::created` with it.
    pub hovered: bool,
}

impl Through {
    /// As the shader reads it.
    pub fn bits(self) -> u32 {
        u32::from(self.selected) | u32::from(self.hovered) << 1
    }
}

#[derive(Default)]
pub struct Scene {
    /// This scene, as no other is (`SceneId`).
    id: SceneId,
    /// Held while the scene is: `Scene::life`.
    life: std::sync::Arc<()>,
    pub objects: Vec<RenderObject>,
    slots: HashMap<ObjectName, u16>,
    /// The tessellations of objects that have bodies, to make their meshes
    /// again when a body is hidden or shown.
    sources: HashMap<ObjectName, Source>,
    /// The meshes of the shared ones.
    meshes: SharedMeshes,
    hidden_bodies: std::collections::BTreeSet<ObjectName>,
    /// Bodies left out of one object alone: an assembly's component, whose
    /// instances of one part each hide their own.
    hidden_in: std::collections::BTreeMap<ObjectName, std::collections::BTreeSet<ObjectName>>,
    /// How often each object's tessellation (`sources`) was set or let
    /// go: its shape's revision, which hiding a body leaves alone (an
    /// extension's tab follows the part by it).
    source_versions: HashMap<ObjectName, u64>,
    /// The last mesh version of each object removed, so one put back under
    /// the same name goes on from it: the renderer keeps an object's mesh
    /// by name and version until a frame drawn without it, and one
    /// removed and put back before the next frame would draw its old mesh
    /// (a running tool's preview).
    retired: HashMap<ObjectName, u64>,
    /// Translucent fills drawn after the meshes (datum planes).
    pub fills: Vec<FillSet>,
    /// Fills the renderer keeps by their key (`KeptFill`).
    pub kept_fills: Vec<KeptFill>,
    /// Pictures laid in the model (a part's reference images), drawn after
    /// the fills, picking nothing.
    pub images: Vec<SceneImage>,
    /// Extra line sets drawn every frame (sketch geometry, previews, grid).
    pub overlays: Vec<LineSet>,
    /// Surfaces coloured per point (an extension's layers).
    pub data: Vec<DataSurface>,
    /// Plain `viewport_bg_bottom` instead of the gradient (face-on in a
    /// sketch, where the grid wants a flat ground).
    pub flat_background: bool,
    /// Encoded pick ids currently selected / preselected, read by the shader.
    pub selected: Vec<u32>,
    pub preselected: Option<u32>,
    /// Lit with `preselected` (a mate's two entities, its row hovered).
    pub preselected_also: Option<u32>,
    /// Encoded pick ids lit as `preselected` is, every one: the set a click
    /// with the keys held would take (a run, a loop, a
    /// body), faces, edges and vertices alike.
    pub preselected_set: Vec<u32>,
    /// Which of what is lit shows through what is in front of it too.
    pub through: Through,
    /// Encoded face ids a running tool makes, tinted (`face_created`).
    pub created: Vec<u32>,
    /// Their tint instead of `face_created` (a cut's, `face_removed`).
    pub created_color: Option<Rgba>,
    /// How faces are lit (the view's Render switch and its matcaps).
    pub shading: Shading,
    /// Bodies' edges drawn (the view's Edges switch); hovered and picked
    /// edges show either way.
    pub hide_edges: bool,
    /// Shadows from the studio's key, and ambient occlusion (the view's
    /// Shadows and Ambient Occlusion switches): drawn at
    /// the renderer's quality (`Renderer::set_quality`) in every look but
    /// Zebra.
    pub shadows: bool,
    pub occlusion: bool,
    /// A ground under the part catching them: a floor
    /// at the bottom of its bounds, along world up, seen from above.
    pub ground: bool,
    /// A section view: the bodies cut away beyond a plane,
    /// for looking only; solids show their cut faces filled.
    pub section: Option<SectionPlane>,
    /// Draft Analysis: the bodies' faces coloured by
    /// their draft against a direction of pull, in place of the look.
    pub draft: Option<DraftAnalysis>,
    /// Wireframe: the bodies' edges alone, those a face
    /// hides drawn faint; faces show only hovered or picked, and still
    /// pick. The view's own edges, as fast as ever: no drawing's exact
    /// hidden lines. Edges show whatever `hide_edges` says; no shadows,
    /// ambient occlusion, ground or clear bodies' passes.
    pub wireframe: bool,
}

/// What Draft Analysis colours faces by: positive draft
/// (facing along the pull by at least `angle`), negative (as far against
/// it) and requires draft (between, a wall the mould would drag on).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DraftAnalysis {
    /// The way the part leaves the mould (world, unit).
    pub pull: [f64; 3],
    /// Degrees.
    pub angle: f64,
}

/// The plane a section view cuts at: what is on the side `normal` points
/// to is cut away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectionPlane {
    pub origin: [f64; 3],
    pub normal: [f64; 3],
}

impl SectionPlane {
    /// Whether `p` is cut away.
    pub fn cuts(&self, p: glam::DVec3) -> bool {
        (p - glam::DVec3::from(self.origin)).dot(glam::DVec3::from(self.normal)) > 0.0
    }
}

/// How the view lights faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shading {
    /// The modelling look: the theme's face colour, lit as a matcap is.
    #[default]
    Plain,
    /// Bodies in their materials and finishes.
    Materials,
    /// A matcap image (`Renderer::set_matcap`), whatever the bodies are.
    Matcap,
    /// Zebra stripes, worked out at every pixel from the reflection, their
    /// edges a pixel soft however close the view: the zebra matcap's image
    /// showed its texels and smeared its bands.
    Zebra,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the scene is still there, for what a renderer keeps of it while
    /// another is drawn: nothing upgrades once its tab is closed.
    pub fn life(&self) -> std::sync::Weak<()> {
        std::sync::Arc::downgrade(&self.life)
    }

    /// Which scene this is: a renderer draws nothing it uploaded for another.
    pub fn id(&self) -> SceneId {
        self.id
    }

    /// The objects something of is lit through what is in front of it
    /// (`through`), all the renderer draws again for it.
    pub fn lit_through(&self) -> Vec<&RenderObject> {
        if self.through == Through::default() {
            return Vec::new();
        }
        let mut slots = std::collections::BTreeSet::new();
        let mut add = |ids: &[u32]| {
            slots.extend(
                ids.iter()
                    .filter_map(|id| crate::pick::PickId::decode(*id))
                    .map(|p| p.slot),
            );
        };
        if self.through.selected {
            add(&self.selected);
        }
        if self.through.hovered {
            add(self.preselected.as_slice());
            add(self.preselected_also.as_slice());
            add(&self.preselected_set);
            add(&self.created);
        }
        let whole =
            |o: &RenderObject| self.through.hovered && o.highlight == Highlight::Preselected;
        self.objects
            .iter()
            .filter(|o| o.visible && (slots.contains(&o.slot) || whole(o)))
            .collect()
    }

    /// What a thumbnail draws of this scene (`thumbnail`): its objects as
    /// they show, nothing picked, no planes or overlays, with edges and in
    /// the bodies' materials and finishes (`group_looks`; a body without
    /// one in the thumbnails' grey) whatever the view's Render and Edges
    /// switches: a part's versions look alike, each as it is made (the
    /// plain look left every material out). A scene of its own, to draw
    /// off the UI thread.
    pub fn picture(&self) -> Scene {
        let mut s = Scene::new();
        // what is see-through only to work on what it hides is whole in a
        // picture; what is drawn around a part edited in
        // context is no part of it
        s.objects = self
            .objects
            .iter()
            .filter(|o| o.visible && !o.name.as_str().starts_with(CONTEXT_PREFIX))
            .map(|o| RenderObject {
                see_through: false,
                faint_edges: false,
                ..o.clone()
            })
            .collect();
        s.slots = self.slots.clone();
        s.shading = Shading::Materials;
        s
    }

    /// [`Self::picture`] with `hidden` bodies left out in place of the ones
    /// the scene hides: a part as another of its display states shows it,
    /// its default for a thumbnail. The objects' looks are
    /// the caller's to set again (`ViewObject::group_looks`), as the
    /// meshes' groups follow what is hidden.
    pub fn picture_hiding(&self, hidden: &std::collections::BTreeSet<ObjectName>) -> Scene {
        let mut s = self.picture();
        for o in &mut s.objects {
            let (Some(source), Some(slot)) = (self.sources.get(&o.name), self.slot_of(&o.name))
            else {
                continue;
            };
            let own = self.hidden_in.get(&o.name);
            o.mesh = Arc::new(MeshData::from_tessellation_hiding(
                slot,
                &source.shape,
                &|b| hidden.contains(b) || own.is_some_and(|x| x.contains(b)),
            ));
            o.mesh_version += 1;
        }
        s
    }

    /// [`Self::picture`] of the objects `shows` names, whether they show now
    /// or not, each with the bodies it says are hidden inside it: an
    /// assembly's components as a display state it is not showing has them,
    /// its default for a thumbnail. A mesh is made again only
    /// where what it hides differs from what the scene hides of it now, once
    /// for all the components hiding the same of one part. The objects'
    /// looks are the caller's to set again, as the meshes' groups follow
    /// what is hidden.
    pub fn picture_showing(
        &self,
        shows: &dyn Fn(&ObjectName) -> Option<std::collections::BTreeSet<ObjectName>>,
    ) -> Scene {
        let mut s = Scene::new();
        s.slots = self.slots.clone();
        s.shading = Shading::Materials;
        let none = std::collections::BTreeSet::new();
        for o in &self.objects {
            let Some(hide) = shows(&o.name) else {
                continue;
            };
            let mut o = o.clone();
            o.visible = true;
            o.see_through = false;
            let now = self.hidden_in.get(&o.name).unwrap_or(&none);
            if &hide != now
                && let (Some(source), Some(slot)) =
                    (self.sources.get(&o.name), self.slot_of(&o.name))
            {
                o.mesh_version += 1;
                // one copy on the GPU for those that draw the same
                o.shared = o.shared.take().filter(|_| source.shared).map(|(key, g)| {
                    let hide: Vec<&str> = hide.iter().map(|b| b.as_str()).collect();
                    (format!("{key}#as:{}", hide.join(",")), g)
                });
                o.mesh = if source.shared {
                    s.meshes.of(&source.shape, hide)
                } else {
                    Arc::new(MeshData::from_tessellation_hiding(
                        slot,
                        &source.shape,
                        &|b| hide.contains(b),
                    ))
                };
            }
            s.objects.push(o);
        }
        s
    }

    /// Returns the object's slot, allocating one if needed.
    pub fn slot_for(&mut self, name: &ObjectName) -> u16 {
        if let Some(s) = self.slots.get(name) {
            return *s;
        }
        // past the last, objects share it: a click finds the first of them,
        // where a panic here would stop the app while drawing
        if self.slots.len() > LAST_SLOT as usize {
            log::warn!("more objects than one scene can tell apart: {name} shares a slot");
            return LAST_SLOT;
        }
        let slot = self.slots.len() as u16;
        self.slots.insert(name.clone(), slot);
        slot
    }

    pub fn slot_of(&self, name: &ObjectName) -> Option<u16> {
        self.slots.get(name).copied()
    }

    pub fn name_for(&self, slot: u16) -> Option<&ObjectName> {
        self.slots.iter().find(|(_, s)| **s == slot).map(|(n, _)| n)
    }

    pub fn upsert(&mut self, name: &ObjectName, shape: &TessellatedShape) -> &mut RenderObject {
        let slot = self.slot_for(name);
        let hidden = &self.hidden_bodies;
        let own = self.hidden_in.get(name);
        let mesh = MeshData::from_tessellation_hiding(slot, shape, &|b| {
            hidden.contains(b) || own.is_some_and(|o| o.contains(b))
        });
        if !shape.result.bodies.is_empty() {
            let source = Source {
                shape: Arc::new(shape.clone()),
                shared: false,
            };
            self.sources.insert(name.clone(), source);
            self.source_changed(name);
        } else {
            self.drop_source(name);
        }
        self.put(name, slot, Arc::new(mesh))
    }

    /// `name` drawing `shape`, which other objects draw too (an assembly's
    /// components of one part): neither is copied, and the mesh is
    /// made once for all of them that hide the same of it. Its ids carry no
    /// object's slot (`RenderObject::id`).
    pub fn upsert_shared(
        &mut self,
        name: &ObjectName,
        shape: &Arc<TessellatedShape>,
    ) -> &mut RenderObject {
        let own = self.hidden_in.get(name).cloned().unwrap_or_default();
        self.upsert_shared_hiding(name, shape, own)
    }

    /// Takes what was made of a tessellation beforehand, for the objects put
    /// in next: found by [`Self::upsert_shared`] while `ready` is kept.
    pub fn take_ready(&mut self, ready: &Ready) {
        self.meshes.0.push(SharedMesh {
            _whole: None,
            of: Arc::downgrade(&ready.shape),
            hidden: BTreeSet::new(),
            mesh: Arc::downgrade(&ready.mesh),
        });
    }

    /// [`Self::upsert_shared`] with `hidden` left out of it alone
    /// ([`Self::set_hidden_in`]): never drawn whole first.
    pub fn upsert_shared_hiding(
        &mut self,
        name: &ObjectName,
        shape: &Arc<TessellatedShape>,
        hidden: BTreeSet<ObjectName>,
    ) -> &mut RenderObject {
        if hidden.is_empty() {
            self.hidden_in.remove(name);
        } else {
            self.hidden_in.insert(name.clone(), hidden);
        }
        let slot = self.slot_for(name);
        let mesh = self.meshes.of(shape, self.hides(name));
        if !shape.result.bodies.is_empty() {
            let source = Source {
                shape: shape.clone(),
                shared: true,
            };
            self.sources.insert(name.clone(), source);
            self.source_changed(name);
        } else {
            self.drop_source(name);
        }
        self.put(name, slot, mesh)
    }

    /// The bodies left out of `name`: the scene's and its own.
    fn hides(&self, name: &ObjectName) -> BTreeSet<ObjectName> {
        let own = self.hidden_in.get(name).into_iter().flatten();
        // another part's, drawn around one edited in context: the bodies the
        // scene hides are that part's, whatever another part calls its own
        if name.as_str().starts_with(CONTEXT_PREFIX) {
            return own.cloned().collect();
        }
        self.hidden_bodies.iter().chain(own).cloned().collect()
    }

    /// `name`'s mesh made again from its tessellation, as what is left out
    /// of it now has it. None: it keeps no tessellation.
    fn remake(&mut self, name: &ObjectName) -> Option<()> {
        let slot = self.slot_of(name)?;
        let source = self.sources.get(name)?;
        let (shape, shared) = (source.shape.clone(), source.shared);
        let hidden = self.hides(name);
        let mesh = if shared {
            self.meshes.of(&shape, hidden)
        } else {
            Arc::new(MeshData::from_tessellation_hiding(slot, &shape, &|b| {
                hidden.contains(b)
            }))
        };
        let o = self.get_mut(name)?;
        o.mesh = mesh;
        o.mesh_version += 1;
        Some(())
    }

    /// `name`'s tessellation was set or let go.
    fn source_changed(&mut self, name: &ObjectName) {
        *self.source_versions.entry(name.clone()).or_default() += 1;
    }

    /// Lets `name`'s tessellation go, counted when there was one.
    fn drop_source(&mut self, name: &ObjectName) {
        if self.sources.remove(name).is_some() {
            self.source_changed(name);
        }
    }

    /// How often `name`'s tessellation changed: equal, the same shape
    /// (whatever was hidden or shown since).
    pub fn source_version(&self, name: &ObjectName) -> u64 {
        self.source_versions.get(name).copied().unwrap_or(0)
    }

    /// One body of `shape` as an object of its own: only its faces, edges
    /// and vertices and only their points, every pick id the object's, so
    /// it picks and lights whole (an extension's tab, where a click takes
    /// a body). Not made again by `set_hidden_bodies`.
    pub fn upsert_body(
        &mut self,
        name: &ObjectName,
        shape: &TessellatedShape,
        body: &ObjectName,
    ) -> &mut RenderObject {
        let mut mesh = MeshData::from_tessellation_hiding(0, shape, &|b| b != body);
        mesh.compact();
        self.upsert_whole(name, mesh)
    }

    /// `mesh` as the object `name`, all of it picking as the object: a
    /// body of a part cut out of it (`upsert_body`; many at once,
    /// `MeshData::bodies`).
    pub fn upsert_whole(&mut self, name: &ObjectName, mut mesh: MeshData) -> &mut RenderObject {
        let slot = self.slot_for(name);
        let whole = PickId::object(slot).encode();
        mesh.unbatch();
        mesh.pick_ids.fill(whole);
        mesh.edges.pick_ids.fill(whole);
        for v in &mut mesh.vertices {
            v.1 = whole;
        }
        self.drop_source(name);
        self.put(name, slot, Arc::new(mesh))
    }

    /// `mesh` as the object `name`, made from nothing the scene keeps (a
    /// Move/Copy's bodies drawn moved, `MeshData::body_only`).
    pub fn upsert_mesh(&mut self, name: &ObjectName, mesh: MeshData) -> &mut RenderObject {
        let slot = self.slot_for(name);
        self.drop_source(name);
        self.put(name, slot, Arc::new(mesh))
    }

    fn put(&mut self, name: &ObjectName, slot: u16, mesh: Arc<MeshData>) -> &mut RenderObject {
        if let Some(i) = self.objects.iter().position(|o| &o.name == name) {
            let o = &mut self.objects[i];
            o.mesh = mesh;
            o.mesh_version += 1;
            return &mut self.objects[i];
        }
        let mesh_version = self.retired.remove(name).map_or(1, |v| v + 1);
        self.objects.push(RenderObject {
            name: name.clone(),
            slot,
            visible: true,
            highlight: Highlight::None,
            pick_only: false,
            see_through: false,
            faint_edges: false,
            lit_as_body: false,
            painted: false,
            color: None,
            group_looks: Vec::new(),
            face_looks: Vec::new(),
            group_solid: Vec::new(),
            uncut: false,
            transform: glam::Mat4::IDENTITY.to_cols_array_2d(),
            shared: None,
            mesh,
            mesh_version,
        });
        self.objects.last_mut().expect("the object just pushed")
    }

    /// Shows only `name`'s edges, in `color`, pickable: the shape a fillet
    /// or a fill builds on, over its preview. No faces, so it hides
    /// nothing and nothing picks it but its edges, and its vertices, which
    /// show nothing (a fill's guide points).
    pub fn upsert_edges(&mut self, name: &ObjectName, shape: &TessellatedShape, color: Rgba) {
        let mesh = Arc::make_mut(&mut self.upsert(name, shape).mesh);
        mesh.unbatch();
        mesh.indices.clear();
        mesh.positions.clear();
        mesh.normals.clear();
        mesh.pick_ids.clear();
        mesh.edges.colors = vec![color; mesh.edges.segments.len()];
    }

    /// The tessellation an object with bodies was made from (`upsert`).
    pub fn source(&self, name: &ObjectName) -> Option<&TessellatedShape> {
        self.sources.get(name).map(|s| &*s.shape)
    }

    /// The same, shared, to work on off the UI thread (a drawing view's
    /// lines from the part's mesh).
    pub fn source_shared(&self, name: &ObjectName) -> Option<std::sync::Arc<TessellatedShape>> {
        self.sources.get(name).map(|s| s.shape.clone())
    }

    pub fn remove(&mut self, name: &ObjectName) {
        if let Some(o) = self.objects.iter().find(|o| &o.name == name) {
            self.retired.insert(name.clone(), o.mesh_version);
        }
        self.objects.retain(|o| &o.name != name);
        self.drop_source(name);
    }

    /// Only the objects `keep` names: the others go as `remove` takes them,
    /// their tessellations with them.
    pub fn retain(&mut self, keep: impl Fn(&ObjectName) -> bool) {
        let mut gone = vec![];
        self.objects.retain(|o| {
            let stays = keep(&o.name);
            if !stays {
                gone.push((o.name.clone(), o.mesh_version));
            }
            stays
        });
        for (name, version) in gone {
            self.drop_source(&name);
            self.retired.insert(name, version);
        }
    }

    /// Bodies (`Body::name`) left out of every mesh: hidden in the
    /// Outliner. Meshes that have bodies are made again when it changes.
    pub fn set_hidden_bodies(&mut self, hidden: std::collections::BTreeSet<ObjectName>) {
        if hidden == self.hidden_bodies {
            return;
        }
        self.hidden_bodies = hidden;
        let names: Vec<ObjectName> = self.sources.keys().cloned().collect();
        for name in names {
            self.remake(&name);
        }
    }

    pub fn get(&self, name: &ObjectName) -> Option<&RenderObject> {
        self.objects.iter().find(|o| &o.name == name)
    }

    /// Bodies left out of `name` alone, its elements keeping their numbers; its
    /// mesh made again where this changes it. Empty: none.
    pub fn set_hidden_in(
        &mut self,
        name: &ObjectName,
        hidden: std::collections::BTreeSet<ObjectName>,
    ) {
        let same = self
            .hidden_in
            .get(name)
            .map_or(hidden.is_empty(), |h| *h == hidden);
        if same {
            return;
        }
        if hidden.is_empty() {
            self.hidden_in.remove(name);
        } else {
            self.hidden_in.insert(name.clone(), hidden);
        }
        self.remake(name);
    }

    /// Whether `name` has bodies left out of it alone.
    pub fn hides_in(&self, name: &ObjectName) -> bool {
        self.hidden_in.contains_key(name)
    }

    /// Whether body `body` is left out of `name` alone.
    pub fn hidden_in_has(&self, name: &ObjectName, body: &str) -> bool {
        self.hidden_in
            .get(name)
            .is_some_and(|h| h.iter().any(|b| b.as_str() == body))
    }

    pub fn get_mut(&mut self, name: &ObjectName) -> Option<&mut RenderObject> {
        self.objects.iter_mut().find(|o| &o.name == name)
    }

    /// [`Self::get_mut`], looked for first where the caller thinks it is: one
    /// going through them all in much their order finds each at once, not by
    /// a search from the first.
    pub fn get_mut_near(&mut self, at: usize, name: &ObjectName) -> Option<&mut RenderObject> {
        let there = self.objects.get(at).is_some_and(|o| &o.name == name);
        let at = match there {
            true => at,
            false => self.objects.iter().position(|o| &o.name == name)?,
        };
        self.objects.get_mut(at)
    }

    /// What a frame shows, for its depth range: the objects shown, the
    /// overlays (sketches, planes' outlines, handles) and the origin's
    /// planes round it. Wider than [`Self::bounds`], so nothing drawn
    /// falls outside the depth range fitted to it.
    pub fn view_bounds(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        let h = crate::overlays::PLANE_HALF_SIZE;
        let mut lo = glam::DVec3::splat(-h);
        let mut hi = glam::DVec3::splat(h);
        // what is drawn around a part edited in context too, or it is cut
        // off by the far plane
        if let Some([a, b]) = self.bounds_of(true) {
            lo = lo.min(glam::DVec3::from_array(a.map(f64::from)));
            hi = hi.max(glam::DVec3::from_array(b.map(f64::from)));
        }
        for set in &self.overlays {
            for [a, b] in &set.segments {
                for p in [a, b] {
                    let p = glam::DVec3::from_array(p.map(f64::from));
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            }
        }
        // a reference image past the part, or it is cut off by the far plane
        for image in &self.images {
            for p in &image.corners {
                let p = glam::DVec3::from_array(p.map(f64::from));
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        Some((lo, hi))
    }

    /// Union of visible object bounds, for zoom-to-fit (each object's box
    /// where its transform puts it). What is drawn around a part edited in
    /// context ([`CONTEXT_PREFIX`]) is left out: a fit is of the part.
    pub fn bounds(&self) -> Option<[[f32; 3]; 2]> {
        self.bounds_of(false)
    }

    /// Points of what [`Self::bounds`] is the box of, for a fit to what is
    /// seen of it (`Camera::fit_seen`): every one of a small model's, an even
    /// share of a big one's.
    pub fn sample_points(&self) -> Vec<glam::DVec3> {
        const MOST: usize = SAMPLES;
        let shown = || {
            self.objects
                .iter()
                .filter(|o| o.visible && !o.name.as_str().starts_with(CONTEXT_PREFIX))
        };
        // (by what is drawn: a mesh with bodies left out has their points)
        let all: usize = shown().map(|o| o.mesh.indices.len()).sum();
        let step = all.div_ceil(MOST).max(1);
        let mut out = Vec::with_capacity(all / step + shown().count());
        for o in shown() {
            let m = glam::Mat4::from_cols_array_2d(&o.transform).as_dmat4();
            let mut put =
                |p: &[f32; 3]| out.push(m.transform_point3(glam::DVec3::from(p.map(f64::from))));
            let n = o.mesh.indices.len();
            if n > MOST {
                let step = (step / n.div_ceil(MOST)).max(1);
                o.mesh.ray_index.samples(&o.mesh, MOST, |points| {
                    points.iter().step_by(step).for_each(&mut put);
                });
            } else {
                let corners = o.mesh.indices.iter().step_by(step);
                corners
                    .filter_map(|&i| o.mesh.positions.get(i as usize))
                    .for_each(&mut put);
            }
        }
        out
    }

    /// [`Self::bounds`] with the overlay lines taken in: what a picture
    /// draws, which may be curves alone, a layout of a part's lines before
    /// any surface.
    pub fn drawn_bounds(&self) -> Option<[[f32; 3]; 2]> {
        let mut out = self.bounds();
        for p in self
            .overlays
            .iter()
            .flat_map(|set| set.segments.iter().flatten())
        {
            let [lo, hi] = out.get_or_insert([*p, *p]);
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        out
    }

    fn bounds_of(&self, context: bool) -> Option<[[f32; 3]; 2]> {
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        let mut any = false;
        for o in self
            .objects
            .iter()
            .filter(|o| o.visible && !o.mesh.indices.is_empty())
            .filter(|o| context || !o.name.as_str().starts_with(CONTEXT_PREFIX))
        {
            let m = glam::Mat4::from_cols_array_2d(&o.transform);
            let [lo, hi] = o.mesh.bbox;
            for k in 0..8 {
                let corner = glam::Vec3::new(
                    if k & 1 == 0 { lo[0] } else { hi[0] },
                    if k & 2 == 0 { lo[1] } else { hi[1] },
                    if k & 4 == 0 { lo[2] } else { hi[2] },
                );
                let p = m.transform_point3(corner);
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
            any = true;
        }
        any.then_some([min, max])
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_shape_revision_rises_with_a_new_tessellation_not_with_hiding() {
        let mut shape = TessellatedShape::default();
        shape
            .result
            .bodies
            .push(cad_protocol::methods::shape::BodyElements {
                body: Some(ObjectName::from("Body")),
                faces: 0,
                edges: 0,
                vertices: 0,
            });
        let mut s = Scene::new();
        let name = ObjectName::from("Part");
        assert_eq!(s.source_version(&name), 0);
        s.upsert(&name, &shape);
        assert_eq!(s.source_version(&name), 1);
        s.set_hidden_bodies([ObjectName::from("Body")].into_iter().collect());
        assert_eq!(s.source_version(&name), 1, "hiding is no new shape");
        s.upsert(&name, &shape);
        assert_eq!(s.source_version(&name), 2);
        s.remove(&name);
        s.upsert(&name, &shape);
        assert_eq!(s.source_version(&name), 4, "removed and put back goes on");
    }
    use super::*;
    use cad_core::ids::ElementName;
    use cad_protocol::methods::shape::{EdgeRange, FaceRange, TessellateResult};

    /// An object removed and put back before the next frame
    /// has a version its old mesh did not, so the renderer, which keeps
    /// meshes by name and version, makes the new one.
    #[test]
    fn an_object_put_back_has_a_new_mesh_version() {
        let mut scene = Scene::new();
        let name: ObjectName = "Preview".into();
        let shape = TessellatedShape::default();
        scene.upsert(&name, &shape);
        scene.upsert(&name, &shape);
        assert_eq!(scene.get_mut(&name).unwrap().mesh_version, 2);
        scene.remove(&name);
        assert_eq!(scene.upsert(&name, &shape).mesh_version, 3);
        assert_eq!(scene.upsert(&"Other".into(), &shape).mesh_version, 1);
    }

    /// An object let go takes its tessellation with it, so
    /// nothing can show what is not there; the ones kept keep theirs.
    #[test]
    fn an_object_not_retained_leaves_no_tessellation() {
        let mut shape = TessellatedShape::default();
        shape
            .result
            .bodies
            .push(cad_protocol::methods::shape::BodyElements {
                body: Some("Body".into()),
                faces: 0,
                edges: 0,
                vertices: 0,
            });
        let mut scene = Scene::new();
        let (kept, gone): (ObjectName, ObjectName) = ("Kept".into(), "Gone".into());
        scene.upsert(&kept, &shape);
        scene.upsert(&gone, &shape);
        scene.retain(|n| n == &kept);
        assert!(scene.get(&gone).is_none() && scene.source(&gone).is_none());
        assert!(scene.get(&kept).is_some() && scene.source(&kept).is_some());
        assert_eq!(scene.upsert(&gone, &shape).mesh_version, 2, "as `remove`");
    }

    #[test]
    fn smooth_normals_face_the_triangles_winding() {
        let p = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ];
        let n = DataSurface::smooth_normals(&p, &[0, 1, 2, 1, 3, 2, 9, 9, 9]);
        assert!(n.iter().all(|v| (v[2] - 1.0).abs() < 1e-6), "{n:?}");
    }

    #[test]
    fn pick_ids_follow_face_ranges() {
        let shape = TessellatedShape {
            positions: vec![[0.0; 3]; 6].into(),
            normals: vec![[0.0, 0.0, 1.0]; 6].into(),
            indices: vec![0, 1, 2, 3, 4, 5],
            edge_positions: vec![[0.0; 3], [1.0; 3], [2.0; 3]],
            vertex_positions: vec![[0.0; 3]],
            result: TessellateResult {
                faces: vec![
                    FaceRange {
                        element: ElementName("Face1".into()),
                        start: 0,
                        count: 3,
                        made_by: None,
                        opens: None,
                        body: None,
                        kind: None,
                    },
                    FaceRange {
                        element: ElementName("Face2".into()),
                        start: 3,
                        count: 3,
                        made_by: None,
                        opens: None,
                        body: None,
                        kind: None,
                    },
                ],
                edges: vec![EdgeRange {
                    element: ElementName("Edge1".into()),
                    start: 0,
                    count: 3,
                    made_by: None,
                    kind: None,
                }],
                vertex_count: 1,
                bbox: [[0.0; 3], [2.0; 3]],
                shape_hash: None,
                bodies: vec![],
                attachments: vec![],
                pieces: vec![],
            },
        };
        let mut scene = Scene::new();
        let obj = scene.upsert(&"Pad".into(), &shape);
        assert_eq!(PickId::decode(obj.mesh.pick_ids[4]).unwrap().index, 2);
        assert_eq!(obj.mesh.edges.segments.len(), 2);
        assert_eq!(scene.bounds(), Some([[0.0; 3], [2.0; 3]]));
        assert_eq!(scene.name_for(0).unwrap().as_str(), "Pad");
    }

    /// Two bodies, a face, an edge and a vertex each: hiding one leaves
    /// its own out and keeps the other's; groups follow the bodies.
    #[test]
    fn hidden_bodies_leave_their_elements_out() {
        use cad_protocol::methods::shape::BodyElements;
        let face = |n: u32, body: &str| FaceRange {
            element: ElementName(format!("Face{n}")),
            start: (n - 1) * 3,
            count: 3,
            made_by: None,
            opens: None,
            body: Some(body.into()),
            kind: None,
        };
        let edge = |n: u32| EdgeRange {
            element: ElementName(format!("Edge{n}")),
            start: (n - 1) * 2,
            count: 2,
            made_by: None,
            kind: None,
        };
        let shape = TessellatedShape {
            positions: vec![[0.0; 3]; 6].into(),
            normals: vec![[0.0, 0.0, 1.0]; 6].into(),
            indices: vec![0, 1, 2, 3, 4, 5],
            edge_positions: vec![[0.0; 3], [1.0; 3], [2.0; 3], [3.0; 3]],
            vertex_positions: vec![[0.0; 3], [1.0; 3]],
            result: TessellateResult {
                faces: vec![face(1, "A"), face(2, "B")],
                edges: vec![edge(1), edge(2)],
                vertex_count: 2,
                bbox: [[0.0; 3], [3.0; 3]],
                shape_hash: None,
                bodies: ["A", "B"]
                    .map(|b| BodyElements {
                        body: Some(b.into()),
                        faces: 1,
                        edges: 1,
                        vertices: 1,
                    })
                    .to_vec(),
                attachments: vec![],
                pieces: vec![],
            },
        };
        let mut scene = Scene::new();
        let o = scene.upsert(&"Part".into(), &shape);
        assert_eq!(o.mesh.indices.len(), 6);
        assert_eq!(o.mesh.groups, vec![0, 0, 0, 1, 1, 1]);
        assert_eq!(
            o.mesh.group_bodies,
            vec![Some("A".into()), Some("B".into())]
        );
        scene.set_hidden_bodies(["A".into()].into_iter().collect());
        let o = &scene.objects[0];
        // B's triangle, with its own points alone
        assert_eq!(o.mesh.indices, vec![0, 1, 2]);
        assert_eq!(
            (o.mesh.positions.len(), &o.mesh.groups[..]),
            (3, &[1, 1, 1][..])
        );
        assert_eq!(o.mesh.edges.segments.len(), 1);
        let vertex = PickId::decode(o.mesh.vertices[0].1).unwrap();
        assert_eq!((o.mesh.vertices.len(), vertex.index), (1, 2));
        assert_eq!(o.mesh_version, 2);
        scene.set_hidden_bodies(Default::default());
        assert_eq!(scene.objects[0].mesh.indices.len(), 6);
    }

    /// Two instances of one part, each hiding its own: what
    /// is left of each keeps its numbers, and the other is not touched.
    #[test]
    fn each_object_hides_bodies_of_its_own() {
        use cad_protocol::methods::shape::BodyElements;
        let face = |n: u32, body: &str| FaceRange {
            element: ElementName(format!("Face{n}")),
            start: (n - 1) * 3,
            count: 3,
            made_by: None,
            opens: None,
            body: Some(body.into()),
            kind: None,
        };
        let shape = TessellatedShape {
            positions: vec![[0.0; 3]; 6].into(),
            normals: vec![[0.0, 0.0, 1.0]; 6].into(),
            indices: vec![0, 1, 2, 3, 4, 5],
            edge_positions: vec![],
            vertex_positions: vec![],
            result: TessellateResult {
                faces: vec![face(1, "A"), face(2, "B")],
                edges: vec![],
                vertex_count: 0,
                bbox: [[0.0; 3], [3.0; 3]],
                shape_hash: None,
                bodies: ["A", "B"]
                    .map(|b| BodyElements {
                        body: Some(b.into()),
                        faces: 1,
                        edges: 0,
                        vertices: 0,
                    })
                    .to_vec(),
                attachments: vec![],
                pieces: vec![],
            },
        };
        let (one, two): (ObjectName, ObjectName) = ("One".into(), "Two".into());
        let mut scene = Scene::new();
        scene.upsert(&one, &shape);
        scene.upsert(&two, &shape);
        let version = scene.get_mut(&two).unwrap().mesh_version;
        scene.set_hidden_in(&one, ["A".into()].into_iter().collect());
        assert!(scene.hides_in(&one) && !scene.hides_in(&two));
        let left = |s: &mut Scene| {
            let m = &s.get_mut(&one).unwrap().mesh;
            (m.indices.clone(), m.groups.to_vec())
        };
        assert_eq!(left(&mut scene), (vec![0, 1, 2], vec![1; 3]), "B's alone");
        let other = scene.get_mut(&two).unwrap();
        assert_eq!(other.mesh.indices.len(), 6, "the other shows it all");
        assert_eq!(other.mesh_version, version, "and is not made again");

        // the mesh made again for a new shape still leaves it out
        scene.upsert(&one, &shape);
        assert_eq!(left(&mut scene), (vec![0, 1, 2], vec![1; 3]));

        // the same again changes nothing; none brings it back
        let at = scene.get_mut(&one).unwrap().mesh_version;
        scene.set_hidden_in(&one, ["A".into()].into_iter().collect());
        assert_eq!(scene.get_mut(&one).unwrap().mesh_version, at);
        scene.set_hidden_in(&one, Default::default());
        assert!(!scene.hides_in(&one));
        assert_eq!(scene.get_mut(&one).unwrap().mesh.indices.len(), 6);
    }

    /// A body as its own object: its face, edge and vertex only, its own
    /// points renumbered, and one pick id for all of it.
    #[test]
    fn a_body_on_its_own() {
        use cad_protocol::methods::shape::BodyElements;
        let face = |n: u32, body: &str| FaceRange {
            element: ElementName(format!("Face{n}")),
            start: (n - 1) * 3,
            count: 3,
            made_by: None,
            opens: None,
            body: Some(body.into()),
            kind: None,
        };
        let edge = |n: u32| EdgeRange {
            element: ElementName(format!("Edge{n}")),
            start: (n - 1) * 2,
            count: 2,
            made_by: None,
            kind: None,
        };
        let shape = TessellatedShape {
            positions: (0..6).map(|i| [i as f32, 0.0, 0.0]).collect(),
            normals: vec![[0.0, 0.0, 1.0]; 6].into(),
            indices: vec![0, 1, 2, 3, 4, 5],
            edge_positions: vec![[0.0; 3], [1.0; 3], [4.0; 3], [5.0; 3]],
            vertex_positions: vec![[0.0; 3], [5.0; 3]],
            result: TessellateResult {
                faces: vec![face(1, "A"), face(2, "B")],
                edges: vec![edge(1), edge(2)],
                vertex_count: 2,
                bbox: [[0.0; 3], [5.0; 3]],
                shape_hash: None,
                bodies: ["A", "B"]
                    .map(|b| BodyElements {
                        body: Some(b.into()),
                        faces: 1,
                        edges: 1,
                        vertices: 1,
                    })
                    .to_vec(),
                attachments: vec![],
                pieces: vec![],
            },
        };
        let mut scene = Scene::new();
        scene.upsert_body(&"Part/A".into(), &shape, &"A".into());
        let o = scene.upsert_body(&"Part/B".into(), &shape, &"B".into());
        let whole = PickId::object(1).encode();
        assert_eq!(o.mesh.indices, vec![0, 1, 2]);
        assert_eq!(o.mesh.positions[0], [3.0, 0.0, 0.0]);
        assert_eq!(o.mesh.positions.len(), 3);
        assert_eq!(o.mesh.pick_ids, vec![whole; 3]);
        assert_eq!(o.mesh.groups, vec![1, 1, 1]);
        assert_eq!(o.mesh.edges.segments, vec![[[4.0; 3], [5.0; 3]]]);
        assert_eq!(o.mesh.edges.pick_ids, vec![whole]);
        assert_eq!(o.mesh.vertices, vec![([5.0; 3], whole)]);
        assert_eq!(o.mesh.bbox, [[3.0, 0.0, 0.0], [5.0; 3]]);
        assert!(scene.source(&"Part/B".into()).is_none());
        assert_eq!(scene.name_for(1).unwrap().as_str(), "Part/B");
    }

    /// n bodies of k faces each, three points a face; the last face of
    /// each body names none (its body is told by the counts).
    fn bodies_shape(n: u32, k: u32) -> TessellatedShape {
        use cad_protocol::methods::shape::BodyElements;
        let faces = n * k;
        let body = |f: u32| format!("B{}", f / k);
        TessellatedShape {
            positions: (0..faces * 3)
                .map(|i| [i as f32, (i % 7) as f32, (i / 3 % k) as f32])
                .collect(),
            normals: vec![[0.0, 0.0, 1.0]; (faces * 3) as usize].into(),
            indices: (0..faces * 3).collect(),
            edge_positions: (0..faces * 2).map(|i| [i as f32, -1.0, 0.0]).collect(),
            vertex_positions: (0..faces).map(|i| [i as f32, -2.0, 0.0]).collect(),
            result: TessellateResult {
                faces: (0..faces)
                    .map(|f| FaceRange {
                        element: ElementName(format!("Face{}", f + 1)),
                        start: f * 3,
                        count: 3,
                        made_by: None,
                        opens: None,
                        body: (f % k != k - 1).then(|| body(f).as_str().into()),
                        kind: None,
                    })
                    .collect(),
                edges: (0..faces)
                    .map(|e| EdgeRange {
                        element: ElementName(format!("Edge{}", e + 1)),
                        start: e * 2,
                        count: 2,
                        made_by: None,
                        kind: None,
                    })
                    .collect(),
                vertex_count: faces,
                bbox: [[0.0; 3], [1.0; 3]],
                shape_hash: None,
                bodies: (0..n)
                    .map(|b| BodyElements {
                        body: Some(format!("B{b}").as_str().into()),
                        faces: k,
                        edges: k,
                        vertices: k,
                    })
                    .collect(),
                attachments: vec![],
                pieces: vec![],
            },
        }
    }

    /// A mesh with a body hidden is boxed round what it draws, so a picture
    /// or a fit frames what shows; with none hidden its
    /// box is the shape's, as it was.
    #[test]
    fn a_mesh_with_a_body_hidden_is_boxed_round_what_it_draws() {
        let shape = bodies_shape(2, 2);
        let all = MeshData::from_tessellation_hiding(0, &shape, &|_| false);
        assert_eq!(all.bbox, [[0.0; 3], [1.0; 3]], "the shape's own");
        let b1 = ObjectName::from("B1");
        let one = MeshData::from_tessellation_hiding(0, &shape, &|b| *b == b1);
        // B0's faces are points 0 to 5; B1's, 6 to 11, are not drawn
        assert_eq!(one.bbox[1][0], 5.0, "{:?}", one.bbox);
        assert_eq!(one.bbox[0][0], 0.0, "{:?}", one.bbox);
    }

    /// An assembly's components of one part keep one tessellation and one
    /// mesh, however many there are: those hiding the same
    /// body of it share another, one changed in place leaves the rest as
    /// they were, and nothing of it stays once they are gone.
    #[test]
    fn components_of_one_part_share_its_mesh() {
        let shape = Arc::new(bodies_shape(3, 2));
        let names: Vec<ObjectName> = ["C1", "C2", "C3", "C4"].map(ObjectName::from).to_vec();
        let mut s = Scene::new();
        for n in &names {
            s.upsert_shared(n, &shape);
        }
        let mesh = |s: &Scene, i: usize| s.get(&names[i]).unwrap().mesh.clone();
        let same = |s: &Scene, a: usize, b: usize| Arc::ptr_eq(&mesh(s, a), &mesh(s, b));
        assert!(same(&s, 0, 1) && same(&s, 0, 3), "one mesh");
        // ours and a source each, nothing copied
        assert_eq!(Arc::strong_count(&shape), 1 + names.len());
        // each says its own slot
        let o = s.get(&names[2]).unwrap();
        let face = o.pick(o.mesh.pick_ids[0]).unwrap();
        assert_eq!((face.slot, face.index), (o.slot, 1));

        // two hide the same body: one mesh of theirs, without it
        let hide: BTreeSet<ObjectName> = [ObjectName::from("B1")].into();
        for i in [1, 2] {
            s.set_hidden_in(&names[i], hide.clone());
        }
        assert!(same(&s, 1, 2) && same(&s, 0, 3) && !same(&s, 0, 1));
        assert_eq!(mesh(&s, 1).indices.len(), mesh(&s, 0).indices.len() / 3 * 2);
        // shown again, the others' mesh
        s.set_hidden_in(&names[1], BTreeSet::new());
        assert!(same(&s, 0, 1));

        // a picture of it hides in two, and copies nothing
        let picture = s.picture();
        assert!(Arc::ptr_eq(&picture.objects[0].mesh, &mesh(&s, 0)));
        let shown = s.picture_showing(&|n| {
            Some(if n == &names[0] {
                hide.clone()
            } else {
                Default::default()
            })
        });
        let (a, c) = (&shown.objects[0], &shown.objects[2]);
        assert!(!Arc::ptr_eq(&a.mesh, &c.mesh) && a.mesh.indices.len() < c.mesh.indices.len());

        // changed in place: that one alone, and not what the next draws
        let before = mesh(&s, 0);
        let o = s.get_mut(&names[3]).unwrap();
        Arc::make_mut(&mut o.mesh).indices.clear();
        assert_eq!(mesh(&s, 0).indices, before.indices);
        s.upsert_shared(&names[3], &shape);
        assert!(same(&s, 0, 3));

        // a part changed: its components draw the new shape
        let next = Arc::new(bodies_shape(3, 3));
        s.upsert_shared(&names[0], &next);
        assert!(!same(&s, 0, 1));
        drop((picture, shown, before));
        s.retain(|_| false);
        assert_eq!(Arc::strong_count(&shape), 1);
    }

    /// A part of thousands of bodies shows in time with its size, not its
    /// bodies times its faces: each face's body found by name, each
    /// edge's and vertex's by the counts (each searched the list).
    #[test]
    fn thousands_of_bodies_show_in_time_with_the_part() {
        let time = |shape: &TessellatedShape| {
            let t = std::time::Instant::now();
            for _ in 0..3 {
                let _ = MeshData::from_tessellation_hiding(0, shape, &|_| false);
            }
            t.elapsed()
        };
        // the same 4000 faces as 20 bodies and as 2000
        let (few, many) = (time(&bodies_shape(20, 200)), time(&bodies_shape(2000, 2)));
        assert!(
            many < few * 4 + std::time::Duration::from_millis(20),
            "20 bodies {few:?}, 2000 bodies {many:?}"
        );
    }

    /// A part's bodies cut out in one pass are what cutting
    /// each out alone makes, and the pass does not grow with the bodies
    /// times the part (a real aircraft held the window for seconds).
    #[test]
    fn a_parts_bodies_in_one_pass() {
        // n bodies of k faces each, three points a face; the last face of
        // each body names none (its body is told by the counts)
        let shape = bodies_shape;
        let small = shape(4, 3);
        let split = MeshData::bodies(&small);
        assert_eq!(split.len(), 4);
        for (name, mesh) in &split {
            let mut alone = MeshData::from_tessellation_hiding(0, &small, &|b| b != name);
            alone.compact();
            alone.pick_ids.fill(0);
            alone.edges.pick_ids.fill(0);
            alone.vertices.iter_mut().for_each(|v| v.1 = 0);
            assert_eq!(mesh, &alone, "{name}");
            assert_eq!(mesh.indices.len(), 9, "its own three faces");
        }
        // 60 bodies of a 600 000-triangle part: one pass, well under the
        // time the body-at-a-time cut took (the same in a debug build)
        let big = shape(60, 10_000);
        let t = std::time::Instant::now();
        let split = MeshData::bodies(&big);
        let once = t.elapsed();
        let t = std::time::Instant::now();
        for (name, _) in split.iter().take(6) {
            let mut alone = MeshData::from_tessellation_hiding(0, &big, &|b| b != name);
            alone.compact();
        }
        let tenth = t.elapsed();
        assert_eq!(split.len(), 60);
        assert!(
            once < tenth,
            "all 60 at once {once:?}, a tenth of them one at a time {tenth:?}"
        );
    }

    /// The bodies asked for alone, each as `bodies`
    /// cuts it; the rest's faces, edges and vertices nowhere; a face no
    /// body holds in each of them. One group each once `one_group`.
    #[test]
    fn only_the_bodies_asked_for_are_cut() {
        let mut shape = bodies_shape(4, 3);
        // a face no body holds, past the bodies' counts
        shape.result.faces.push(FaceRange {
            element: ElementName("Face13".into()),
            start: 0,
            count: 3,
            made_by: None,
            opens: None,
            body: None,
            kind: None,
        });
        let all = MeshData::bodies(&shape);
        let some = MeshData::bodies_where(&shape, &|b| ["B1", "B3"].contains(&b.as_str()));
        let names: Vec<&str> = some.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["B1", "B3"]);
        for (name, mesh) in &some {
            let (_, whole) = all.iter().find(|(n, _)| n == name).unwrap();
            assert_eq!(mesh, whole, "{name}");
            // its own three faces and the one no body holds
            assert_eq!(mesh.indices.len(), 12, "{name}");
            assert_eq!(mesh.edges.segments.len(), 3, "{name}");
            assert_eq!(mesh.vertices.len(), 3, "{name}");
        }
        let (name, mut mesh) = some.into_iter().nth(1).unwrap();
        mesh.one_group(&name);
        assert!(mesh.groups.iter().all(|g| *g == 0));
        assert_eq!(mesh.group_bodies, vec![Some(name)]);
    }

    /// A part as the client puts pieces back together (`meshes::join`):
    /// a body a piece, keyed by its name and `version`, `k` faces of
    /// three points and an edge each, numbered on across them.
    fn pieces_shape(bodies: &[(&str, u32, u32)]) -> TessellatedShape {
        use cad_protocol::methods::shape::{BodyElements, MeshPiece};
        let mut shape = TessellatedShape::default();
        for (i, (name, k, version)) in bodies.iter().enumerate() {
            for _ in 0..*k {
                let (f, e) = (
                    shape.result.faces.len() as u32,
                    shape.result.edges.len() as u32,
                );
                shape.result.faces.push(FaceRange {
                    element: ElementName(format!("Face{}", f + 1)),
                    start: f * 3,
                    count: 3,
                    made_by: None,
                    opens: None,
                    body: Some((*name).into()),
                    kind: None,
                });
                shape.result.edges.push(EdgeRange {
                    element: ElementName(format!("Edge{}", e + 1)),
                    start: e * 2,
                    count: 2,
                    made_by: None,
                    kind: None,
                });
                let x = i as f32;
                shape
                    .positions
                    .extend([[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]]);
                shape.normals.extend([[0.0, 0.0, 1.0]; 3]);
                shape.edge_positions.extend([[x, 0.0, 0.0], [x, 1.0, 0.0]]);
                shape.vertex_positions.push([x, 0.0, 0.0]);
            }
            shape.result.bodies.push(BodyElements {
                body: Some((*name).into()),
                faces: *k,
                edges: *k,
                vertices: *k,
            });
            shape.result.pieces.push(MeshPiece {
                key: format!("{name}#{version}"),
                counts: [*k, *k, *k],
                ..Default::default()
            });
        }
        shape.indices = (0..shape.positions.len() as u32).collect();
        shape.result.vertex_count = shape.vertex_positions.len() as u32;
        shape
    }

    /// A face's triangles share their corners, so a run's
    /// last corner is often an earlier point: the run has every point its
    /// triangles use, not those up to that one.
    #[test]
    fn a_run_has_every_point_its_triangles_share() {
        let mut shape = pieces_shape(&[("a", 1, 0), ("b", 1, 0)]);
        let first = shape.positions.len() as u32;
        // the second piece's face a square: 0 1 2, 2 3 0
        shape.positions.push([9.0, 9.0, 0.0]);
        shape.normals.push([0.0, 0.0, 1.0]);
        let at = first - 3;
        shape.indices.truncate(3);
        shape
            .indices
            .extend([at, at + 1, at + 2, at + 2, at + 3, at]);
        shape.result.faces[1].count = 6;
        let mesh = MeshData::from_tessellation(1, &shape);
        assert!(!mesh.batches.is_empty());
        for r in &mesh.batches {
            for &v in &mesh.indices[r.indices.start as usize..r.indices.end as usize] {
                assert!(r.vertices.contains(&v), "{v} in {:?}", r.vertices);
            }
        }
    }

    fn many(n: usize) -> Vec<(String, u32, u32)> {
        (0..n)
            .map(|i| (format!("B{i}"), 1 + i as u32 % 3, 1))
            .collect()
    }

    fn as_refs(b: &[(String, u32, u32)]) -> Vec<(&str, u32, u32)> {
        b.iter().map(|(n, k, v)| (n.as_str(), *k, *v)).collect()
    }

    /// A part sent as pieces is drawn in runs that cover
    /// every triangle and edge once, in order, each holding its pick ids
    /// and groups less its bases; a shape not sent as pieces is one run.
    #[test]
    fn a_part_sent_as_pieces_draws_in_runs() {
        let bodies = many(300);
        let shape = pieces_shape(&as_refs(&bodies));
        let mesh = MeshData::from_tessellation(3, &shape);
        let runs = &mesh.batches;
        assert!(runs.len() > 4 && runs.len() < 100, "{} runs", runs.len());
        let (mut tris, mut segs) = (0, 0);
        for r in runs {
            assert_eq!(r.indices.start, tris, "the runs follow each other");
            assert_eq!(r.segments.start, segs);
            (tris, segs) = (r.indices.end, r.segments.end);
            for &v in &mesh.indices[r.indices.start as usize..r.indices.end as usize] {
                assert!(r.vertices.contains(&v));
                let id = PickId::decode(mesh.pick_ids[v as usize]).unwrap();
                assert!(id.index > r.bases[0], "a face of the run, past its base");
                assert!(mesh.groups[v as usize] >= r.bases[3]);
            }
        }
        assert_eq!(tris as usize, mesh.indices.len());
        assert_eq!(segs as usize, mesh.edges.segments.len());
        let plain = TessellatedShape {
            result: TessellateResult {
                pieces: vec![],
                ..shape.result.clone()
            },
            ..shape.clone()
        };
        assert!(MeshData::from_tessellation(3, &plain).batches.is_empty());
    }

    /// A body changed, added or hidden makes new the run it is in, and
    /// the runs before and after keep their keys (the GPU's copies), its
    /// faces numbered on from new bases.
    #[test]
    fn a_change_to_one_body_leaves_the_other_runs() {
        let keys = |b: &[(String, u32, u32)], hidden: &dyn Fn(&ObjectName) -> bool| {
            MeshData::from_tessellation_hiding(0, &pieces_shape(&as_refs(b)), hidden)
                .batches
                .iter()
                .map(|r| r.key)
                .collect::<std::collections::HashSet<u64>>()
        };
        let before = many(300);
        let was = keys(&before, &|_| false);
        let new = |now: &std::collections::HashSet<u64>| now.difference(&was).count();
        // a body in the middle gains faces: a new mesh under a new key
        let mut changed = before.clone();
        changed[150] = ("B150".into(), 7, 2);
        assert_eq!(new(&keys(&changed, &|_| false)), 1, "its run alone");
        // one added and one removed
        let mut added = before.clone();
        added.insert(100, ("New".into(), 2, 1));
        assert!(new(&keys(&added, &|_| false)) <= 2, "the run it joins");
        let mut removed = before.clone();
        removed.remove(200);
        assert!(new(&keys(&removed, &|_| false)) <= 1);
        // hidden in the Outliner
        let hidden = |b: &ObjectName| b.as_str() == "B42";
        assert_eq!(new(&keys(&before, &hidden)), 1);
    }
}
