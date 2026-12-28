//! What a running tool has picked, as geometry to light in the view
//! (standard 6). While a tool previews, the view shows its
//! result, whose faces are numbered afresh, so the scene's own pick ids
//! would light other faces (`viewport`); the picked references are named
//! on the part as it was before the tool, so their triangles and lines
//! are taken from that shape and drawn as overlays. Worked out again
//! only when the picks or those shapes change, its triangles kept on the
//! GPU (`KeptFill`) meanwhile: whole bodies picked are a part's worth of
//! triangles, copied and uploaded every frame.
//!
//! A tool on its contract lights every pick of every
//! input, whatever its kind and whatever the tool: faces,
//! edges and vertices here, bodies and the faces features made too;
//! sketches, their regions, curves and points, planes, axes and points
//! where the view draws them (`viewport_scene`). Each box's picks light
//! in a colour of its own, its entries' dots in it (`cad.pick_inputs`,
//! `box_color`): a Combine's main body apart from the
//! bodies it takes. The entry selected in a box lights apart, more
//! strongly: its faces in its box's full colour against
//! the others' 45%, its edges wider. GPUI-free.

use crate::app_state::OpenDocument;
use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::feature::ElementRef;
use cad_render::{FillSet, KeptFill};
use cad_theme::{Rgba, Theme};
use std::collections::HashSet;
use std::sync::Arc;

/// Triangles and line segments of the picked elements, mm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lit {
    pub triangles: Vec<[[f32; 3]; 3]>,
    pub segments: Vec<[[f32; 3]; 2]>,
    /// Picked vertices.
    pub points: Vec<[f32; 3]>,
}

/// What a tool has picked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picked {
    /// Single faces, edges, vertices.
    pub refs: Vec<ElementRef>,
    /// Whole bodies, by name.
    pub bodies: Vec<cad_core::ids::ObjectName>,
    /// Every face these features made.
    pub makers: Vec<cad_core::ids::ObjectName>,
}

impl Picked {
    /// And one of a tool's picks, of what this lights; what the view draws
    /// itself (a sketch, a plane) adds nothing.
    fn add(&mut self, p: &cad_tools::Pick) {
        use cad_tools::Element;
        match p.element {
            Element::Face(_) | Element::Edge(_) | Element::Vertex
                if !p.at.element.as_str().is_empty() =>
            {
                self.refs.push(crate::tool_bind::wire(&p.at))
            }
            // a place (a hole's centre) lights the face it is on
            Element::Place => self.refs.push(crate::tool_bind::face_of_place(&p.at)),
            Element::Body => self.bodies.push(p.at.object.clone()),
            Element::Feature => self.makers.push(p.at.object.clone()),
            _ => {}
        }
    }

    pub fn is_empty(&self) -> bool {
        self.refs.is_empty() && self.bodies.is_empty() && self.makers.is_empty()
    }
}

impl Lit {
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty() && self.segments.is_empty() && self.points.is_empty()
    }

    pub fn add(&mut self, other: Lit) {
        self.triangles.extend(other.triangles);
        self.segments.extend(other.segments);
        self.points.extend(other.points);
    }
}

/// The geometry of what is picked in `shape`; what is not in it adds
/// nothing.
pub fn geometry(shape: &TessellatedShape, picked: &Picked) -> Lit {
    let mut out = Lit::default();
    let tri = |out: &mut Lit, f: &cad_protocol::methods::shape::FaceRange| {
        let (a, n) = (f.start as usize, f.count as usize);
        for t in shape
            .indices
            .get(a..a + n)
            .unwrap_or_default()
            .chunks_exact(3)
        {
            let p = |i: u32| shape.positions.get(i as usize).copied();
            if let (Some(x), Some(y), Some(z)) = (p(t[0]), p(t[1]), p(t[2])) {
                out.triangles.push([x, y, z]);
            }
        }
    };
    // sets: asked of every face of the part, when there are any (one
    // element's place is asked of each of a part's thousands, `as_held`)
    let bodies: HashSet<&ObjectName> = picked.bodies.iter().collect();
    let makers: HashSet<&ObjectName> = picked.makers.iter().collect();
    if !bodies.is_empty() || !makers.is_empty() {
        for f in &shape.result.faces {
            let body = f.body.as_ref().is_some_and(|b| bodies.contains(b));
            let made = f.made_by.as_ref().is_some_and(|m| makers.contains(m));
            if body || made {
                tri(&mut out, f);
            }
        }
    }
    // `FaceN` is the Nth face as the kernel lists them: looked up there
    // first, a search only when it is not (a frame lights a thousand
    // picks on a part of thousands of faces)
    let face = |name: &ElementName| {
        name.index()
            .and_then(|i| shape.result.faces.get((i as usize).checked_sub(1)?))
            .filter(|f| &f.element == name)
            .or_else(|| shape.result.faces.iter().find(|f| &f.element == name))
    };
    let edge = |name: &ElementName| {
        name.index()
            .and_then(|i| shape.result.edges.get((i as usize).checked_sub(1)?))
            .filter(|e| &e.element == name)
            .or_else(|| shape.result.edges.iter().find(|e| &e.element == name))
    };
    for r in &picked.refs {
        let name = &r.element;
        if let Some(f) = face(name) {
            tri(&mut out, f);
        } else if let Some(e) = edge(name) {
            let (a, n) = (e.start as usize, e.count as usize);
            let pts = shape.edge_positions.get(a..a + n).unwrap_or_default();
            out.segments.extend(pts.windows(2).map(|w| [w[0], w[1]]));
        } else if let Some(i) = name.index().filter(|_| name.as_str().starts_with("Vertex"))
            && let Some(p) = shape.vertex_positions.get(i as usize - 1)
        {
            out.points.push(*p);
        }
    }
    out
}

/// What the running tool lights, as last worked out, and what from.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    from: Option<From>,
    /// Each box's faces in its colour (`cad.pick_inputs`),
    /// kept on the GPU while they stay.
    pub fills: Vec<KeptFill>,
    /// Each box's picked edges and vertices, in its colour.
    pub lines: Vec<BoxLines>,
    /// The entry selected in a box: lit apart, its own
    /// triangles, segments and points, in its box's colour.
    pub chosen: Lit,
    pub chosen_color: Rgba,
}

/// A box's picked edges' segments and picked vertices, mm, in its colour.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoxLines {
    pub color: Rgba,
    pub segments: Vec<[[f32; 3]; 2]>,
    pub points: Vec<[f32; 3]>,
}

impl Shown {
    /// Every box's picked edges' segments, the first box's first.
    pub fn segments(&self) -> Vec<[[f32; 3]; 2]> {
        self.lines
            .iter()
            .flat_map(|l| l.segments.iter().copied())
            .collect()
    }
}

/// The colour box `slot` lights its picks in (`cad.pick_inputs`, round
/// again past the last): its edges', and its faces' at the selection's
/// alpha.
pub fn box_color(theme: &Theme, slot: usize) -> Rgba {
    let all = &theme.cad.pick_inputs;
    all[slot % all.len()]
}

// ======================================================================
// DON'T DELETE ME.
//
// Everything a running tool holds in a box lights in the view in its
// box's colour, whatever it is: a sketch's curve or point, a sketch whole
// or its regions, a plane, a reference axis or point. The view draws those
// itself (not the part's faces and edges, which `sync` above lights), and
// each drawer asks [`Held`] here, never works the colour out on its own.
//
// Why it is here: a sketch's centreline picked as a revolve's axis did not
// light, again (a recurring report). The profile's sketch was drawn as
// picked, every curve of it, the centreline too, so taking the centreline
// as the axis changed nothing on screen; held curves took the selection's
// green whatever their box; a reference axis or point held in a box was
// not lit at all. Each time one drawer was fixed another kept its own
// rule. One source, and `viewport_scene`'s tests
// (`every_pick_a_box_holds_lights_in_its_colour`) fail when a drawer
// draws a held pick otherwise or draws over it. Keep both.
// ======================================================================

/// How a pick held in a running tool's box lights: its box's colour
/// (softer while another entry is selected in its box),
/// and whether it is the entry selected (drawn wider, over the rest).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldLit {
    pub color: Rgba,
    pub chosen: bool,
}

/// What a running tool holds in its boxes, by reference as the view names
/// it (a whole object by its name and no element), each with how it
/// lights. See the note above: DON'T DELETE ME.
#[derive(Clone, Debug, Default)]
pub struct Held {
    each: Vec<(ElementRef, HeldLit)>,
    /// An entry is selected in a box: the others light softer.
    pub choice: bool,
}

impl Held {
    /// What the running tool holds now: a tool on its contract every
    /// pick of every box, each in its box's colour (`box_color`); any
    /// other tool what it was given (`viewport_scene::tool_refs`), in the
    /// first box's, the selection's.
    pub fn of(doc: &OpenDocument, theme: &Theme) -> Held {
        let Some(t) = doc.feature_tool.as_ref() else {
            return Held::default();
        };
        let mut out = Held::default();
        if let Some(on) = &t.contract {
            let o = crate::tool_bind::options_of(t);
            for (slot, p, chosen) in on.lit_in(&o) {
                // a curve of the Curves joined to others lights whole, the
                // one curve its box holds
                for element in doc.joined_elements(&p.at.object, &p.at.element) {
                    let mut r = crate::tool_bind::wire(&p.at);
                    r.element = element;
                    if !out.each.iter().any(|(x, _)| *x == r) {
                        let color = box_color(theme, slot);
                        out.each.push((r, HeldLit { color, chosen }));
                    }
                }
            }
            out.choice = on.selected.is_some();
            // the one whose row the pointer is on, over all of them, in the
            // pre-selection's colour; a region by its fill
            let pointed = on.pointed_picks(&o).iter();
            for p in pointed.filter(|p| p.element != cad_tools::Element::Region) {
                let r = crate::tool_bind::wire(&p.at);
                let color = theme.cad.edge_preselected;
                let chosen = true;
                out.each.retain(|(x, _)| *x != r);
                out.each.push((r, HeldLit { color, chosen }));
            }
        }
        for r in crate::viewport_scene::tool_refs(doc) {
            if !out.each.iter().any(|(x, _)| x == r) {
                let color = box_color(theme, 0);
                let lit = HeldLit {
                    color,
                    chosen: false,
                };
                out.each.push((r.clone(), lit));
            }
        }
        out
    }

    /// Whether the tool holds nothing the view draws.
    pub fn is_empty(&self) -> bool {
        self.each.is_empty()
    }

    /// How `object`'s `element` lights, held; none when no box holds it.
    pub fn lit(&self, object: &ObjectName, element: &str) -> Option<HeldLit> {
        self.each
            .iter()
            .find(|(r, _)| &r.object == object && r.element.as_str() == element)
            .map(|(_, h)| self.soft(*h))
    }

    /// How a whole object lights, held (a plane, an axis, a point, a
    /// sketch whole).
    pub fn object(&self, object: &ObjectName) -> Option<HeldLit> {
        self.lit(object, "")
    }

    /// A sketch held as a profile, whole or by some of its regions: how
    /// its own curves light (its construction curves are no profile and
    /// light only where a box holds them, as an axis).
    pub fn profile(&self, sketch: &ObjectName) -> Option<HeldLit> {
        self.each
            .iter()
            .find(|(r, _)| {
                &r.object == sketch
                    && (r.element.as_str().is_empty()
                        || crate::app_state::region_index(&r.element).is_some())
            })
            .map(|(_, h)| self.soft(*h))
    }

    fn soft(&self, h: HeldLit) -> HeldLit {
        if self.choice && !h.chosen {
            HeldLit {
                color: h.color.with_alpha(h.color.a * 0.4),
                ..h
            }
        } else {
            h
        }
    }
}

/// What a tool on its contract has picked, of what this lights (faces,
/// edges and vertices of the part, whole bodies, what features made), box
/// by box, each with its place among the tool's inputs, which says its
/// colour; and of that the entry selected in a box, with
/// its box's place. Sketches, planes, axes and points, and the curves no
/// body holds, the view draws itself.
pub fn picked_on(
    on: &crate::tool_model::OnContract,
    o: &cad_tools::Options,
) -> (Vec<(usize, Picked)>, (usize, Picked)) {
    let mut all: Vec<(usize, Picked)> = vec![];
    let mut chosen = (0, Picked::default());
    for (slot, p, selected) in on.lit_in(o) {
        let into = if selected {
            chosen.0 = slot;
            &mut chosen.1
        } else {
            let at = all.iter().position(|(s, _)| *s == slot).unwrap_or_else(|| {
                all.push((slot, Picked::default()));
                all.len() - 1
            });
            &mut all[at].1
        };
        into.add(p);
    }
    (all, chosen)
}

/// What it was worked out from: the picks box by box, the shapes they
/// were taken from (held, so each is the shape it was while held), the
/// feature whose own picks are named on what shows, and the colours.
#[derive(Clone, Debug)]
struct From {
    picked: Vec<(usize, Picked)>,
    before: Option<Arc<TessellatedShape>>,
    shown: Option<Arc<TessellatedShape>>,
    feature: Option<ObjectName>,
    /// What the tool builds on, shown over its preview, and its shape: a
    /// pick named on it (a fillet's edge) lights there.
    base: Option<(ObjectName, Arc<TessellatedShape>)>,
    /// The boxes' colours (`cad.pick_inputs`), and how strongly the
    /// faces of those not selected light.
    colors: [Rgba; 4],
    strength: f32,
    chosen: (usize, Picked),
}

impl PartialEq for From {
    fn eq(&self, other: &Self) -> bool {
        let same =
            |a: &Option<Arc<TessellatedShape>>, b: &Option<Arc<TessellatedShape>>| match (a, b) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
        self.picked == other.picked
            && same(&self.before, &other.before)
            && same(&self.shown, &other.shown)
            && self.feature == other.feature
            && match (&self.base, &other.base) {
                (Some((a, x)), Some((b, y))) => a == b && Arc::ptr_eq(x, y),
                (None, None) => true,
                _ => false,
            }
            && self.colors == other.colors
            && self.strength == other.strength
            && self.chosen == other.chosen
    }
}

impl From {
    /// Nothing yet, of a running tool's picks, which are named on `shapes`.
    fn of(shapes: Shapes, feature: Option<ObjectName>, theme: &Theme) -> Self {
        From {
            picked: vec![],
            before: shapes.before,
            shown: shapes.shown,
            feature,
            base: shapes.base,
            colors: theme.cad.pick_inputs,
            strength: 0.0,
            chosen: (0, Picked::default()),
        }
    }

    /// Nothing yet, of what the view shows as `shape`.
    fn on(shape: Arc<TessellatedShape>, theme: &Theme) -> Self {
        let shapes = Shapes {
            before: Some(shape),
            shown: None,
            base: None,
        };
        Self::of(shapes, None, theme)
    }

    fn with(mut self, picked: Picked) -> Self {
        self.picked = vec![(0, picked)];
        self
    }

    /// Picks where each is named: on what the tool builds on (a fillet's
    /// edge), on the part as it was before the tool, or as shown where it
    /// was picked on the preview.
    fn lit_of(&self, p: &Picked) -> Lit {
        let on_base = |r: &ElementRef| self.base.as_ref().is_some_and(|(b, _)| *b == r.object);
        let (own, rest): (Vec<_>, Vec<_>) = p
            .refs
            .iter()
            .cloned()
            .partition(|r| self.feature.as_ref() == Some(&r.object));
        let (based, rest): (Vec<_>, Vec<_>) = rest.into_iter().partition(on_base);
        let mut lit = Lit::default();
        if let Some((_, shape)) = &self.base {
            lit.add(geometry(
                shape,
                &Picked {
                    refs: based,
                    ..Default::default()
                },
            ));
        }
        if let Some(shape) = &self.before {
            lit.add(geometry(
                shape,
                &Picked {
                    refs: rest,
                    bodies: p.bodies.clone(),
                    makers: p.makers.clone(),
                },
            ));
        }
        if let Some(shape) = &self.shown {
            lit.add(geometry(
                shape,
                &Picked {
                    refs: own,
                    ..Default::default()
                },
            ));
        }
        lit
    }
}

/// The bodies of `p` by every name their faces show them by, the lasting id
/// they are picked by among them: their state at the bar, what the last build
/// said they show as (once a feature changed one, its faces name that
/// feature's state). A Move's bodies are none of it: they show moved, lit
/// there (`move_preview`), never where they were, where the view hides them.
fn name_bodies(doc: &OpenDocument, t: &crate::feature_edit::FeatureTool, p: &mut Picked) {
    if p.bodies.is_empty() {
        return;
    }
    let moved = crate::move_preview::moved_picks(doc);
    p.bodies.retain(|b| !moved.contains(b));
    let mut shown = vec![];
    for id in &p.bodies {
        shown.extend(
            doc.bodies()
                .iter()
                .filter(|b| &b.id == id && &b.name != id)
                .map(|b| b.name.clone()),
        );
        // a pattern standing for every body it made:
        // each of them, its id the pattern's name and a number
        let made = format!("{id}#");
        shown.extend(
            doc.bodies()
                .iter()
                .filter(|b| b.id.as_str().starts_with(&made))
                .map(|b| b.name.clone()),
        );
        shown.extend(
            t.placed
                .iter()
                .filter(|r| &r.element.object == id)
                .filter_map(|r| r.body.clone()),
        );
    }
    p.bodies.extend(shown);
}

/// The shapes a running tool's picks are named on, for `sync` and
/// `place_of` alike.
struct Shapes {
    /// The part as it was before the tool; before the feature, editing
    /// it (`OpenDocument::pick_shape`).
    before: Option<Arc<TessellatedShape>>,
    /// What shows now: a pick made on the preview is named on the
    /// feature itself and is there.
    shown: Option<Arc<TessellatedShape>>,
    /// What it builds on, with its shape: a pick named on it (a fillet's
    /// edge) is there.
    base: Option<(ObjectName, Arc<TessellatedShape>)>,
}

fn shapes(doc: &OpenDocument, t: &crate::feature_edit::FeatureTool) -> Shapes {
    let shown = doc
        .scene
        .objects
        .first()
        .and_then(|o| doc.scene.source_shared(&o.name));
    let before = if t.editing.is_some() {
        doc.pick_shape.clone()
    } else {
        doc.before_tool
            .as_ref()
            .and_then(|(_, s)| s.clone())
            .or_else(|| shown.clone())
    };
    let base = t
        .base
        .as_ref()
        .and_then(|b| Some((b.clone(), doc.scene.source_shared(b)?)));
    Shapes {
        before,
        shown,
        base,
    }
}

/// The shape one of the running tool's picks is named on, as `sync`
/// lights it: its own feature's on what shows, what it builds on's on
/// that, anything else on the part before the tool (an edit's, before
/// the feature).
fn named_on(
    doc: &OpenDocument,
    t: &crate::feature_edit::FeatureTool,
    r: &ElementRef,
) -> Option<Arc<TessellatedShape>> {
    let s = shapes(doc, t);
    match s.base {
        _ if t.feature.as_ref() == Some(&r.object) => s.shown,
        Some((b, shape)) if b == r.object => Some(shape),
        _ => s.before,
    }
}

/// Where one of the running tool's picks of an edge or a vertex is, on
/// the shape `sync` lights it on: an edge's polyline, a vertex's point,
/// mm. What the view shows cannot say: a feature opened for editing has
/// its references named on the part before it, which shows only once
/// its input is taken away, and a build's preview
/// numbers its edges afresh. None for a face, a sketch's curve or point
/// (`OpenDocument::curve_points` has those), or what is not there.
pub fn place_of(doc: &OpenDocument, r: &ElementRef) -> Option<Vec<glam::DVec3>> {
    let (kind, _) = r.element.parse()?;
    if kind == cad_core::ids::ElementKind::Face {
        return None;
    }
    let t = doc.feature_tool.as_ref()?;
    let shape = named_on(doc, t, r)?;
    let lit = geometry(
        &shape,
        &Picked {
            refs: vec![r.clone()],
            ..Default::default()
        },
    );
    let v = |p: [f32; 3]| glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
    match lit.segments.first() {
        Some(first) => Some(
            std::iter::once(first[0])
                .chain(lit.segments.iter().map(|s| s[1]))
                .map(v)
                .collect(),
        ),
        None => lit.points.first().map(|p| vec![v(*p)]),
    }
}

/// Where each face, edge and vertex of a shape is, found by a grid of
/// where it lies: what an element the view shows is named on another
/// shape of the part (`pick_space`), looked up at a pointer move's cost.
/// Made once a shape, kept while it is the one asked of
/// (`index_of`).
struct PlaceIndex {
    cells: std::collections::HashMap<(cad_core::ids::ElementKind, [i64; 3]), Vec<usize>>,
    places: Vec<(ElementName, Place)>,
    /// Each face's and edge's box (`places`' index, its low and high
    /// corners, mm): what [`PlaceIndex::within`] looks through.
    boxes: Vec<(usize, glam::DVec3, glam::DVec3)>,
}

/// The grid's cell, mm: a few times `SAME_MM`, so one place is within a
/// cell of the other.
const CELL_MM: f64 = 0.25;

fn cell(p: glam::DVec3) -> [i64; 3] {
    (p / CELL_MM).floor().as_i64vec3().to_array()
}

impl Place {
    /// The point it is filed by: a face's centre, an edge's middle along
    /// it, a vertex.
    fn key(&self) -> glam::DVec3 {
        match self {
            Place::Face { centre, .. } => *centre,
            Place::Vertex(p) => *p,
            Place::Edge(points) => middle(points),
        }
    }
}

/// A polyline's middle by length along it.
fn middle(a: &[glam::DVec3]) -> glam::DVec3 {
    let total: f64 = a.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let mut left = total / 2.0;
    for w in a.windows(2) {
        let l = (w[1] - w[0]).length();
        if l >= left {
            return w[0] + (w[1] - w[0]) * (left / l.max(1e-12));
        }
        left -= l;
    }
    a.first().copied().unwrap_or_default()
}

impl PlaceIndex {
    fn of(shape: &TessellatedShape) -> Self {
        use cad_core::ids::ElementKind;
        let mut index = Self {
            cells: Default::default(),
            places: vec![],
            boxes: vec![],
        };
        let one = |r: &ElementName| Picked {
            refs: vec![ElementRef {
                object: ObjectName::default(),
                element: r.clone(),
            }],
            ..Default::default()
        };
        let names = shape
            .result
            .faces
            .iter()
            .map(|f| (ElementKind::Face, f.element.clone()))
            .chain(
                shape
                    .result
                    .edges
                    .iter()
                    .map(|e| (ElementKind::Edge, e.element.clone())),
            )
            .chain((1..=shape.vertex_positions.len()).map(|i| {
                (
                    ElementKind::Vertex,
                    ElementName::new(ElementKind::Vertex, i as u32),
                )
            }));
        for (kind, name) in names {
            let lit = geometry(shape, &one(&name));
            let Some(place) = Place::of(&lit) else {
                continue;
            };
            let at = index.places.len();
            if kind != ElementKind::Vertex {
                let v = |p: [f32; 3]| glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
                let points = lit
                    .triangles
                    .iter()
                    .flatten()
                    .chain(lit.segments.iter().flatten())
                    .map(|p| v(*p));
                let (lo, hi) = points.fold(
                    (glam::DVec3::splat(f64::MAX), glam::DVec3::splat(f64::MIN)),
                    |(lo, hi), p| (lo.min(p), hi.max(p)),
                );
                index.boxes.push((at, lo, hi));
            }
            index
                .cells
                .entry((kind, cell(place.key())))
                .or_default()
                .push(at);
            index.places.push((name, place));
        }
        index
    }

    /// The face or edge of this shape that `shown` (one element of
    /// another shape of the part, as the view shows it) lies within, where
    /// it is not the same place (`find`): a face the tool's preview
    /// trimmed (a fillet's face, its edges rounded) on the face it was, an
    /// edge shortened on the edge it was. A face lies within one whose
    /// triangles hold most of its triangles' middles, facing the same way;
    /// an edge along one end to end. Without it a face clicked again on a
    /// fillet's preview was named as the feature's own and held again, and
    /// again.
    fn within(
        &self,
        shape: &TessellatedShape,
        kind: cad_core::ids::ElementKind,
        shown: &Lit,
    ) -> Option<&ElementName> {
        use cad_core::ids::ElementKind;
        let v = |p: [f32; 3]| glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
        let near = |p: glam::DVec3, lo: glam::DVec3, hi: glam::DVec3, tol: f64| {
            (0..3).all(|k| p[k] >= lo[k] - tol && p[k] <= hi[k] + tol)
        };
        let kind_of = |i: usize| self.places[i].0.parse().map(|(k, _)| k);
        match kind {
            ElementKind::Face => {
                let first = shown.triangles.first()?;
                let p = v(first[0]);
                // the faces whose boxes hold its first corner, the one it
                // lies within
                self.boxes
                    .iter()
                    .filter(|(i, lo, hi)| {
                        kind_of(*i) == Some(ElementKind::Face) && near(p, *lo, *hi, WITHIN_MM)
                    })
                    .find(|(i, ..)| {
                        lies_within(shown, &geometry(shape, &one_ref(&self.places[*i].0)))
                    })
                    .map(|(i, ..)| &self.places[*i].0)
            }
            ElementKind::Edge => {
                let first = shown.segments.first()?;
                let mut line = vec![v(first[0])];
                line.extend(shown.segments.iter().map(|s| v(s[1])));
                let mid = middle(&line);
                self.boxes
                    .iter()
                    .filter(|(i, lo, hi)| {
                        kind_of(*i) == Some(ElementKind::Edge) && near(mid, *lo, *hi, SAME_MM)
                    })
                    .find(|(i, ..)| match &self.places[*i].1 {
                        Place::Edge(theirs) => along(&line, theirs),
                        _ => false,
                    })
                    .map(|(i, ..)| &self.places[*i].0)
            }
            ElementKind::Vertex => None,
        }
    }

    /// The element of `kind` at `place`, if the shape has one there.
    fn find(&self, kind: cad_core::ids::ElementKind, place: &Place) -> Option<&ElementName> {
        let [x, y, z] = cell(place.key());
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(at) = self.cells.get(&(kind, [x + dx, y + dy, z + dz])) else {
                        continue;
                    };
                    if let Some(i) = at.iter().find(|i| self.places[**i].1.same(place)) {
                        return Some(&self.places[*i].0);
                    }
                }
            }
        }
        None
    }
}

thread_local! {
    /// The last shape indexed (`index_of`), known by the shape itself,
    /// not kept alive by it.
    static INDEXED: std::cell::RefCell<Option<(std::sync::Weak<TessellatedShape>, std::rc::Rc<PlaceIndex>)>> =
        const { std::cell::RefCell::new(None) };
}

/// `shape`'s places, made once while it is the shape asked of.
fn index_of(shape: &Arc<TessellatedShape>) -> std::rc::Rc<PlaceIndex> {
    INDEXED.with(|kept| {
        let mut kept = kept.borrow_mut();
        if let Some((weak, index)) = kept.as_ref()
            && weak.upgrade().is_some_and(|s| Arc::ptr_eq(&s, shape))
        {
            return index.clone();
        }
        let index = std::rc::Rc::new(PlaceIndex::of(shape));
        *kept = Some((Arc::downgrade(shape), index.clone()));
        index
    })
}

/// `clicked`, an element of the part as the view shows it, named where
/// the running tool's picks of the part are named: on the part before the
/// tool (before the feature, editing it), which the view shows numbered
/// afresh once a build replaced it, or the part as built while an edit
/// opens. Its name there by its place; `Err` for
/// what the part before has nowhere (the feature's own). `Ok(None)`:
/// named there already.
fn pick_space(
    doc: &OpenDocument,
    t: &crate::feature_edit::FeatureTool,
    clicked: &ElementRef,
) -> Result<Option<ElementName>, ()> {
    let part = doc.state.part.as_ref().map(|p| &p.name);
    if part != Some(&clicked.object) {
        return Ok(None);
    }
    // a preview a build named on the part before: by those names, never by
    // place (an edge carried on lies nowhere on the part before)
    if let Some(names) = doc.named_before_of(&clicked.object) {
        return match names.get(&clicked.element) {
            None => Ok(None),
            Some(Some(name)) => Ok(Some(name.clone())),
            Some(None) => Err(()),
        };
    }
    let Some((kind, _)) = clicked.element.parse() else {
        return Ok(None);
    };
    let (Some(before), Some(shown)) = (
        shapes(doc, t).before,
        doc.scene.source_shared(&clicked.object),
    ) else {
        return Ok(None);
    };
    if Arc::ptr_eq(&before, &shown) {
        return Ok(None);
    }
    let Some(place) = shown_place(doc, clicked) else {
        return Ok(None);
    };
    let index = index_of(&before);
    if let Some(name) = index.find(kind, &place) {
        return Ok(Some(name.clone()));
    }
    // trimmed by the preview: on the element it was
    let shown_lit = geometry(
        &shown,
        &Picked {
            refs: vec![clicked.clone()],
            ..Default::default()
        },
    );
    index
        .within(&before, kind, &shown_lit)
        .cloned()
        .map(Some)
        .ok_or(())
}

/// How far off one mesh of a face another of it may be and still lie in
/// it, mm: a hair past both meshes' deflection from the true surface.
const WITHIN_MM: f64 = 0.2;

/// Whether face `shown` (its triangles) lies within face `theirs`: most
/// of its triangles' middles on theirs, facing the same way. A face a
/// tool's preview trimmed (a fillet's face, its edges rounded) lies within
/// the face it was.
fn lies_within(shown: &Lit, theirs: &Lit) -> bool {
    let v = |p: [f32; 3]| glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
    let tris = &shown.triangles;
    if tris.is_empty() || theirs.triangles.is_empty() {
        return false;
    }
    let step = (tris.len() / 24).max(1);
    let (mut n, mut on) = (0usize, 0usize);
    for [a, b, c] in tris.iter().step_by(step) {
        let (a, b, c) = (v(*a), v(*b), v(*c));
        let (p, normal) = ((a + b + c) / 3.0, (b - a).cross(c - a).normalize_or_zero());
        n += 1;
        let hit = theirs.triangles.iter().any(|[x, y, z]| {
            let (x, y, z) = (v(*x), v(*y), v(*z));
            let m = (y - x).cross(z - x).normalize_or_zero();
            m.dot(normal) > 0.7 && point_to_triangle(p, x, y, z) <= WITHIN_MM
        });
        if hit {
            on += 1;
        }
    }
    on * 10 >= n * 6
}

/// One element of a shape by its name, as `geometry` takes it.
fn one_ref(name: &ElementName) -> Picked {
    Picked {
        refs: vec![ElementRef {
            object: ObjectName::default(),
            element: name.clone(),
        }],
        ..Default::default()
    }
}

/// How far `p` is from triangle `abc`, mm.
fn point_to_triangle(p: glam::DVec3, a: glam::DVec3, b: glam::DVec3, c: glam::DVec3) -> f64 {
    // the nearest point of the triangle (Ericson's, by region)
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (p - a).length();
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (p - b).length();
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let t = d1 / (d1 - d3);
        return (p - (a + ab * t)).length();
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (p - c).length();
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let t = d2 / (d2 - d6);
        return (p - (a + ac * t)).length();
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let t = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (p - (b + (c - b) * t)).length();
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (p - (a + ab * v + ac * w)).length()
}

/// Where an element of the model is, to tell whether two names name one
/// place: an edge's polyline, a vertex's point, a
/// face's centre and area, mm.
#[derive(Clone, Debug, PartialEq)]
enum Place {
    Edge(Vec<glam::DVec3>),
    Vertex(glam::DVec3),
    Face { centre: glam::DVec3, area: f64 },
}

/// Off by no more than this, mm, one place is the other's: beyond the
/// views' tessellation (`TESSELLATION_MM`, 0.05 mm off a curve at most),
/// and a hair beyond float noise, never as far as a model's next edge.
const SAME_MM: f64 = 0.06;

impl Place {
    /// The place of what `lit` holds, of one element: its first edge's
    /// polyline, its point, or its triangles' centre and area.
    fn of(lit: &Lit) -> Option<Place> {
        let v = |p: [f32; 3]| glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
        if !lit.triangles.is_empty() {
            let (mut area, mut sum) = (0.0, glam::DVec3::ZERO);
            for [a, b, c] in &lit.triangles {
                let (a, b, c) = (v(*a), v(*b), v(*c));
                let s = (b - a).cross(c - a).length() / 2.0;
                area += s;
                sum += (a + b + c) / 3.0 * s;
            }
            return (area > 0.0).then(|| Place::Face {
                centre: sum / area,
                area,
            });
        }
        if let Some(first) = lit.segments.first() {
            let mut points = vec![v(first[0])];
            points.extend(lit.segments.iter().map(|s| v(s[1])));
            return Some(Place::Edge(points));
        }
        lit.points.first().map(|p| Place::Vertex(v(*p)))
    }

    /// Whether this is `other`, the one place by another name: an edge
    /// running along the other end to end (the kernel's points of it, or
    /// another tessellation's), a vertex on the other, a face with the
    /// other's centre and area.
    fn same(&self, other: &Place) -> bool {
        match (self, other) {
            (Place::Vertex(a), Place::Vertex(b)) => (*a - *b).length() <= SAME_MM,
            (Place::Edge(a), Place::Edge(b)) => along(a, b) && along(b, a),
            (Place::Face { centre: a, area: x }, Place::Face { centre: b, area: y }) => {
                let tol = SAME_MM.max(0.01 * x.max(*y).sqrt());
                (*a - *b).length() <= tol && (x - y).abs() <= 0.02 * x.max(*y) + 1e-9
            }
            _ => false,
        }
    }
}

/// Whether polyline `a`'s ends and middle lie on polyline `b`.
fn along(a: &[glam::DVec3], b: &[glam::DVec3]) -> bool {
    if a.len() < 2 || b.len() < 2 {
        return false;
    }
    let off = |p: glam::DVec3| {
        b.windows(2)
            .map(|w| {
                let (s, e) = (w[0], w[1]);
                let d = e - s;
                let t = if d.length_squared() > 0.0 {
                    ((p - s).dot(d) / d.length_squared()).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (s + d * t - p).length()
            })
            .fold(f64::MAX, f64::min)
    };
    // the middle by length along it, not its middle point's index (the
    // kernel's points are spaced evenly, a tessellation's are not)
    let last = a[a.len() - 1];
    [a[0], middle(a), last]
        .into_iter()
        .all(|p| off(p) <= SAME_MM)
}

/// Where a face, edge or vertex the view shows is, on the shape it
/// shows it from.
fn shown_place(doc: &OpenDocument, r: &ElementRef) -> Option<Place> {
    let shape = doc.scene.source_shared(&r.object)?;
    Place::of(&geometry(
        &shape,
        &Picked {
            refs: vec![r.clone()],
            ..Default::default()
        },
    ))
}

/// Where the running tool's picks are, asked of each once a click: where
/// the engine said each is as built (`FeatureTool::placed`), else on the
/// shape it is named on (as `named_on`, the shapes taken once).
struct HeldPlaces<'a> {
    placed: std::collections::HashMap<&'a ElementRef, &'a [[f64; 3]]>,
    shapes: Shapes,
    feature: Option<&'a ObjectName>,
}

impl<'a> HeldPlaces<'a> {
    fn of(doc: &OpenDocument, t: &'a crate::feature_edit::FeatureTool) -> Self {
        Self {
            placed: t
                .placed
                .iter()
                .filter(|q| !q.points.is_empty())
                .map(|q| (&q.element, q.points.as_slice()))
                .collect(),
            shapes: shapes(doc, t),
            feature: t.feature.as_ref(),
        }
    }

    /// What `r` is on the shape it is named on: a face's triangles.
    fn lit(&self, r: &ElementRef) -> Option<Lit> {
        let s = &self.shapes;
        let shape = match &s.base {
            _ if self.feature == Some(&r.object) => s.shown.as_ref(),
            Some((b, shape)) if *b == r.object => Some(shape),
            _ => s.before.as_ref(),
        }?;
        Some(geometry(
            shape,
            &Picked {
                refs: vec![r.clone()],
                ..Default::default()
            },
        ))
    }

    fn place(&self, r: &ElementRef) -> Option<Place> {
        let v = |p: &[f64; 3]| glam::DVec3::from_array(*p);
        let face = r.element.as_str().starts_with("Face");
        if let Some(points) = self.placed.get(r).filter(|_| !face) {
            return Some(match points {
                [p] => Place::Vertex(v(p)),
                points => Place::Edge(points.iter().map(v).collect()),
            });
        }
        let s = &self.shapes;
        let shape = match &s.base {
            _ if self.feature == Some(&r.object) => s.shown.as_ref(),
            Some((b, shape)) if *b == r.object => Some(shape),
            _ => s.before.as_ref(),
        }?;
        Place::of(&geometry(
            shape,
            &Picked {
                refs: vec![r.clone()],
                ..Default::default()
            },
        ))
    }
}

/// `pick`, clicked on `clicked` (a face, edge or vertex as the view shows
/// it), as the running tool holds it: a place it
/// holds under another name (named on the part before the feature, by
/// the engine's last build, on a shape the view no longer shows) is that
/// pick, so a click on it takes it out again and no box holds it twice.
/// Anything else as it is.
pub fn as_held(
    doc: &OpenDocument,
    t: &crate::feature_edit::FeatureTool,
    mut pick: cad_tools::Pick,
    clicked: &ElementRef,
) -> cad_tools::Pick {
    use cad_tools::Element;
    let model = |e: &Element| matches!(e, Element::Face(_) | Element::Edge(_) | Element::Vertex);
    let Some(on) = t.contract.as_ref() else {
        return pick;
    };
    // a body: one held by its lasting id is the body its faces show by
    // another name (its state before the feature, at the bar)
    if pick.element == Element::Body {
        let o = crate::tool_bind::options_of(t);
        let id = body_id_of(doc, t, &pick.at.object);
        let held = on
            .tool
            .inputs_now(&o)
            .flat_map(|i| on.inputs.of(i.id).iter())
            .filter(|q| q.element == Element::Body)
            .find(|q| q.at.object == pick.at.object || body_id_of(doc, t, &q.at.object) == id);
        if let Some(q) = held {
            pick.at = q.at.clone();
            pick.owner = q.owner.clone();
        }
        return pick;
    }
    let Some((kind, _)) = clicked.element.parse() else {
        return pick;
    };
    if !model(&pick.element) {
        return pick;
    }
    // named where its picks of the part are, by its place: a name the
    // view shows it by now names another place there
    if pick.at.object == clicked.object {
        match pick_space(doc, t, clicked) {
            Ok(Some(name)) => pick.at.element = name,
            Ok(None) => {}
            // what the part before has nowhere: the feature's own, named
            // on it, never by a name the part before gives another
            Err(()) => {
                if let Some(f) = &t.feature {
                    pick.at.object = f.clone();
                }
            }
        }
    }
    let o = crate::tool_bind::options_of(t);
    let held = || {
        on.tool
            .inputs_now(&o)
            .flat_map(|i| on.inputs.of(i.id).iter())
    };
    // held under this very name: the toggle knows it
    if held().any(|q| q.at == pick.at) {
        return pick;
    }
    let same_kind = |q: &&cad_tools::Pick| {
        model(&q.element) && q.at.element.parse().map(|(k, _)| k) == Some(kind)
    };
    if !held().any(|q| same_kind(&q)) {
        return pick;
    }
    let Some(mine) = shown_place(doc, clicked) else {
        return pick;
    };
    let places = HeldPlaces::of(doc, t);
    for q in held().filter(same_kind) {
        if places
            .place(&crate::tool_bind::wire(&q.at))
            .is_some_and(|q| mine.same(&q))
        {
            pick.at = q.at.clone();
            return pick;
        }
    }
    // a face the preview trimmed, clicked where a held one is (held on
    // what the tool builds on, shown over its preview, and clicked again
    // on the preview): that one, taken out again, never held twice
    if kind == cad_core::ids::ElementKind::Face
        && let Some(shown) = doc.scene.source_shared(&clicked.object)
    {
        let mine = geometry(
            &shown,
            &Picked {
                refs: vec![clicked.clone()],
                ..Default::default()
            },
        );
        for q in held().filter(same_kind) {
            if places
                .lit(&crate::tool_bind::wire(&q.at))
                .is_some_and(|theirs| lies_within(&mine, &theirs) || lies_within(&theirs, &mine))
            {
                pick.at = q.at.clone();
                return pick;
            }
        }
    }
    pick
}

/// A body's lasting id, by any name the view or the tool names it by:
/// the name its faces show it by in the part before the feature, as the
/// engine's last build said (`PlacedRef::body`), or at the bar
/// (`ops::body_id`); else the name itself.
pub fn body_id_of(
    doc: &OpenDocument,
    t: &crate::feature_edit::FeatureTool,
    name: &ObjectName,
) -> ObjectName {
    t.placed
        .iter()
        .chain(&t.only)
        .find(|r| r.body.as_ref() == Some(name) && r.element.element.as_str().is_empty())
        .map(|r| r.element.object.clone())
        .unwrap_or_else(|| crate::app_state::ops::body_id(doc, name))
}

/// What the hover lights of a body or a feature a click takes whole by
/// its face (`OpenDocument::tool_hover`): every face of it as the view
/// shows it, in the pre-selection's colour, kept on the GPU while the
/// pointer stays on it.
#[derive(Clone, Debug, Default)]
pub struct HoverLit {
    from: Option<From>,
    pub fill: Option<KeptFill>,
    /// An edge of a part not drawn (`RenderObject::pick_only`), which the shader
    /// cannot light, or one whose row in the tool's panel is pointed at.
    pub segments: Vec<[[f32; 3]; 2]>,
    /// Vertices whose rows are.
    pub points: Vec<[f32; 3]>,
}

/// What the pointer is on of the running tool's picks, by a row of its panel: what `sync` lights of it, where it lights it. `None` off
/// every row.
fn row_pointed(doc: &OpenDocument, theme: &Theme) -> Option<From> {
    let t = doc.feature_tool.as_ref()?;
    let on = t.contract.as_ref()?;
    let picks = on.pointed_picks(&crate::tool_bind::options_of(t));
    if picks.is_empty() {
        return None;
    }
    let mut picked = Picked::default();
    for p in picks {
        picked.add(p);
    }
    name_bodies(doc, t, &mut picked);
    Some(From::of(shapes(doc, t), t.feature.clone(), theme).with(picked))
}

/// Brings what the hover lights whole (`OpenDocument::hover_lit`) in line
/// with what a click under the pointer takes, before a frame is built:
/// worked out again only when that or the shape it is on changed.
pub fn sync_hover(doc: &mut OpenDocument, theme: &Theme) {
    use cad_tools::Element;
    let want = row_pointed(doc, theme).or_else(|| {
        // the Group filter's hover: the group's bodies and faces, edges
        // and vertices, whatever of it the pointer is over
        if let Some(g) = doc.group_hover {
            let part = doc.state.part.as_ref()?.name.clone();
            let shape = doc.scene.source_shared(&part)?;
            let picked = doc.group_picked(g);
            return (!picked.is_empty()).then(|| From::on(shape, theme).with(picked));
        }
        let p = doc.tool_hover.as_ref()?;
        let (object, element) = doc.hover_element.as_ref()?;
        let shape = doc.scene.source_shared(object)?;
        let picked = match p.element {
            Element::Body => Picked {
                bodies: vec![doc.body_of_face(object, element)?.clone()],
                ..Default::default()
            },
            Element::Feature => Picked {
                makers: vec![p.at.object.clone()],
                ..Default::default()
            },
            // under what a tool shows in its place: a click takes this, and the
            // shader draws nothing of a part it does not draw
            _ if doc.scene.get(object).is_some_and(|o| o.pick_only) => Picked {
                refs: vec![ElementRef {
                    object: object.clone(),
                    element: element.clone(),
                }],
                ..Default::default()
            },
            _ => return None,
        };
        Some(From::on(shape, theme).with(picked))
    });
    if doc.hover_lit.from == want {
        return;
    }
    let lit = want
        .as_ref()
        .map(|from| from.lit_of(&from.picked[0].1))
        .unwrap_or_default();
    let (segments, points) = (lit.segments, lit.points);
    let fill = {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 62);
        (!lit.triangles.is_empty()).then(|| KeptFill {
            key: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            fill: Arc::new(FillSet {
                triangles: lit.triangles,
                color: theme.cad.face_preselected,
                on_top: false,
            }),
            at: 0,
        })
    };
    doc.hover_lit = HoverLit {
        from: want,
        fill,
        segments,
        points,
    };
}

/// Brings what Show Me How lights (`OpenDocument::guide_lit`)
/// in line with the step's picks: faces and edges of the part, the faces of
/// whole features and bodies, in the guide's colour; a sketch's curves the
/// scene draws itself (`viewport_scene`). The box round all of them is where
/// the label goes and what Show It frames.
pub fn sync_guide(doc: &mut OpenDocument, theme: &Theme) {
    let want = (|| {
        let part = doc.state.part.as_ref()?;
        let shape = doc.scene.source_shared(&part.name)?;
        let mut picked = Picked::default();
        for r in &doc.guide_refs {
            if r.object == part.name && !r.element.0.is_empty() {
                picked.refs.push(ElementRef {
                    object: r.object.clone(),
                    element: r.element.clone(),
                });
            } else if part.bodies.iter().any(|b| b.name == r.object) {
                picked.bodies.push(r.object.clone());
            } else if r.element.0.is_empty()
                && !doc.is_sketch(&r.object)
                && part.features.iter().any(|f| f.name == r.object)
            {
                picked.makers.push(r.object.clone());
            }
        }
        (!picked.is_empty()).then(|| From::on(shape, theme).with(picked))
    })();
    if doc.guide_lit.from == want && doc.guide_lit_for == doc.guide_refs {
        return;
    }
    doc.guide_lit_for = doc.guide_refs.clone();
    let lit = want
        .as_ref()
        .map(|from| from.lit_of(&from.picked[0].1))
        .unwrap_or_default();
    let mut lo = glam::DVec3::splat(f64::INFINITY);
    let mut hi = glam::DVec3::splat(f64::NEG_INFINITY);
    let mut take = |p: [f32; 3]| {
        let p = glam::DVec3::new(p[0].into(), p[1].into(), p[2].into());
        lo = lo.min(p);
        hi = hi.max(p);
    };
    lit.triangles.iter().flatten().copied().for_each(&mut take);
    lit.segments.iter().flatten().copied().for_each(&mut take);
    // a sketch's curves: where they are drawn
    for r in &doc.guide_refs {
        let Some((state, [o, x, y, _])) = doc.sketches.get(&r.object) else {
            continue;
        };
        // a curve, or the whole sketch
        let id = r
            .element
            .0
            .strip_prefix("Geo")
            .and_then(|n| n.parse::<i64>().ok());
        let whole = r.element.0.is_empty();
        for g in state
            .geometry
            .iter()
            .filter(|g| (whole && !g.construction) || Some(i64::from(g.id.0)) == id)
        {
            for p in crate::viewport_scene::polyline(&g.geometry, 1.0) {
                let w = *o + *x * p[0] + *y * p[1];
                take(w.as_vec3().to_array());
            }
        }
    }
    // a plane: its square as drawn
    let fit = doc.plane_fit_bounds();
    for r in doc.guide_refs.iter().filter(|r| r.element.0.is_empty()) {
        if let Some(plane) = doc.all_planes().iter().find(|p| p.name == r.object) {
            for p in doc.plane_quad_in(plane, fit) {
                take(p.as_vec3().to_array());
            }
        }
    }
    doc.guide_bounds = lo.cmple(hi).all().then_some((lo, hi));
    let fill = {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 60);
        (!lit.triangles.is_empty()).then(|| KeptFill {
            key: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            fill: Arc::new(FillSet {
                triangles: lit.triangles,
                color: theme
                    .ui
                    .show_me
                    .with_alpha(theme.cad.face_selected.a.max(0.45)),
                on_top: false,
            }),
            at: 0,
        })
    };
    doc.guide_lit = HoverLit {
        from: want,
        fill,
        segments: lit.segments,
        points: lit.points,
    };
}

/// Brings what Bend Data lights (`OpenDocument::bend_lit`) in line with the bend chosen
/// in its panel: its round faces, on the folded part. In the flat its line lights
/// instead (`viewport_scene`), whose faces are numbered otherwise.
pub fn sync_bend(doc: &mut OpenDocument, theme: &Theme) {
    let want = (|| {
        if doc.lies_flat() {
            return None;
        }
        let faces = doc.bend_chosen_faces();
        if faces.is_empty() {
            return None;
        }
        let object = doc.scene.objects.first()?.name.clone();
        let shape = doc.scene.source_shared(&object)?;
        let refs = faces
            .into_iter()
            .map(|element| ElementRef {
                object: object.clone(),
                element,
            })
            .collect();
        let picked = Picked {
            refs,
            ..Default::default()
        };
        Some(From::on(shape, theme).with(picked))
    })();
    if doc.bend_lit.from == want {
        return;
    }
    let fill = want.as_ref().and_then(|from| {
        let lit = from.lit_of(&from.picked[0].1);
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 61);
        (!lit.triangles.is_empty()).then(|| KeptFill {
            key: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            fill: Arc::new(FillSet {
                triangles: lit.triangles,
                color: theme.cad.face_selected,
                on_top: false,
            }),
            at: 0,
        })
    });
    doc.bend_lit = HoverLit {
        from: want,
        fill,
        ..Default::default()
    };
}

/// Brings what the running tool lights (`OpenDocument::tool_lit`) in
/// line with its picks, before a frame is built: worked out again only
/// when they or the shapes they are on changed.
pub fn sync(doc: &mut OpenDocument, theme: &Theme) {
    let Some(t) = &doc.feature_tool else {
        doc.tool_lit = Shown::default();
        return;
    };
    // on its contract: every pick of every input, box by box, the
    // selected apart
    let (mut picked, mut chosen) = match &t.contract {
        Some(on) => picked_on(on, &crate::tool_bind::options_of(t)),
        None => (
            vec![(0, crate::feature_ops::lit(t))],
            (0, Picked::default()),
        ),
    };
    for p in picked
        .iter_mut()
        .map(|(_, p)| p)
        .chain(std::iter::once(&mut chosen.1))
    {
        name_bodies(doc, t, p);
    }
    picked.retain(|(_, p)| !p.is_empty());
    if picked.is_empty() && chosen.1.is_empty() {
        doc.tool_lit = Shown::default();
        return;
    }
    let from = From {
        picked,
        // the others softer while one is selected in its box
        strength: theme.cad.face_selected.a
            * if t.contract.as_ref().is_some_and(|on| on.selected.is_some()) {
                0.2
            } else {
                0.45
            },
        chosen,
        ..From::of(shapes(doc, t), t.feature.clone(), theme)
    };
    if doc.tool_lit.from.as_ref() == Some(&from) {
        return;
    }
    let color = |slot: usize| from.colors[slot % from.colors.len()];
    // new triangles, never mistaken for others the GPU has
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let (mut fills, mut lines) = (vec![], vec![]);
    for (slot, p) in &from.picked {
        let lit = from.lit_of(p);
        if !lit.triangles.is_empty() {
            fills.push(KeptFill {
                key: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                fill: Arc::new(FillSet {
                    triangles: lit.triangles,
                    color: color(*slot).with_alpha(from.strength),
                    on_top: false,
                }),
                at: 0,
            });
        }
        if !lit.segments.is_empty() || !lit.points.is_empty() {
            lines.push(BoxLines {
                color: color(*slot),
                segments: lit.segments,
                points: lit.points,
            });
        }
    }
    let chosen = from.lit_of(&from.chosen.1);
    let chosen_color = color(from.chosen.0);
    doc.tool_lit = Shown {
        from: Some(from),
        fills,
        lines,
        chosen,
        chosen_color,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::ids::ElementName;
    use cad_protocol::methods::shape::{EdgeRange, FaceRange};

    fn r(e: &str) -> ElementRef {
        ElementRef {
            object: "Part".into(),
            element: ElementName(e.into()),
        }
    }

    #[test]
    fn a_picked_face_edge_and_vertex_give_their_own_geometry() {
        let mut s = TessellatedShape {
            positions: vec![[0.; 3], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]].into(),
            indices: vec![0, 1, 2, 1, 3, 2],
            edge_positions: vec![[0.; 3], [1., 0., 0.], [1., 1., 0.]],
            vertex_positions: vec![[5., 5., 5.]],
            ..Default::default()
        };
        let fr = |e: &str, start, count| FaceRange {
            element: ElementName(e.into()),
            start,
            count,
            made_by: None,
            opens: None,
            body: None,
            kind: None,
        };
        s.result.faces = vec![fr("Face1", 0, 3), fr("Face2", 3, 3)];
        s.result.edges = vec![EdgeRange {
            element: ElementName("Edge1".into()),
            start: 0,
            count: 3,
            made_by: None,
            kind: None,
        }];
        let picked = Picked {
            refs: vec![r("Face2"), r("Edge1"), r("Vertex1"), r("Face9")],
            ..Default::default()
        };
        let lit = geometry(&s, &picked);
        assert_eq!(
            lit.triangles,
            vec![[[1., 0., 0.], [1., 1., 0.], [0., 1., 0.]]]
        );
        assert_eq!(lit.segments.len(), 2);
        assert_eq!(lit.points, vec![[5., 5., 5.]]);
        // listed out of order: found all the same
        s.result.faces.reverse();
        assert_eq!(geometry(&s, &picked).triangles, lit.triangles);
    }
}
