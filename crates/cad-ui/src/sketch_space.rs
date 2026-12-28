//! A 3D sketch in the app. The
//! sketcher works on what the view sees (`cad_sketch::space::Lens`); here is
//! what only the app can say: which plane the view is normal to, where a click
//! comes down, and a face under the pointer.
//!
//! Where a point lands, in this order:
//!
//! 1. on what it snapped to, which it is then held to;
//! 2. on the plane the view is normal to;
//! 3. on the face the pointer is over, which it stays on;
//! 4. as deep as what is nearest it on the screen: the last point placed, else
//!    the nearest of the sketch and the model, else the origin.
//!
//! ⌘ held makes no relation, as anywhere in a sketch: no snap, and a point over a
//! face lands on it and is left free.

use crate::app_state::{AppState, Mode, OpenDocument, SketchSession};
use crate::sketch_edit::{Mods, SpaceEdit};
use cad_protocol::methods::feature::ElementRef;
use cad_protocol::methods::sketch as psketch;
use cad_protocol::sketch::{GeoRef, Point2, Point3, PointPos, SpacePlane, SpaceShape};
use cad_render::camera::Projection;
use cad_sketch::SketchState;
use cad_sketch::items::SketchItem;
use cad_sketch::model::underlay_index;
use cad_sketch::snap::{Snap, SnapKind};
use cad_sketch::space::{Click, Lens, on_shape_at, shape_of};
use cad_words::ui::sketch_space as words;
use glam::DVec3;

/// How near a view's direction is to a plane's normal to be normal to it.
const NORMAL: f64 = 1.0 - 4e-5;

/// What the plane a relation of a 3D sketch is read on is called where it is
/// drawn. The sketch keeps `label` in English in every language, so a standard
/// plane, which it names no object for, is told by where it is.
pub fn plane_shown(p: &SpacePlane) -> String {
    use cad_core::document::OriginPlane;
    let standard = OriginPlane::ALL
        .into_iter()
        .find(|s| s.kept_name() == p.label && s.frame() == p.frame);
    match standard {
        Some(s) => s.shown_name().to_owned(),
        None if p.label == cad_words::ui::app_state::FACE.english() => {
            cad_words::ui::app_state::FACE.text().to_owned()
        }
        None => cad_words::shown_step(&p.label),
    }
}

impl OpenDocument {
    /// The plane the view is normal to: the one Normal To looked at
    /// (`looked_at`, a flat face's too), else the one clicked in the tree if
    /// it is among them, else the first of them, the standard planes coming
    /// first.
    pub fn view_plane(&self) -> Option<SpacePlane> {
        let along = self.camera.direction();
        let normal_to =
            |frame: &[[f64; 3]; 4]| DVec3::from_array(frame[3]).dot(along).abs() >= NORMAL;
        if let Some(p) = self.looked_at.as_ref().filter(|p| normal_to(&p.frame)) {
            return Some(p.clone());
        }
        let planes: Vec<_> = self
            .all_planes()
            .iter()
            .filter(|p| normal_to(&p.frame))
            .collect();
        let first = *planes.first()?;
        let picked = self
            .editor
            .as_ref()
            .and_then(|e| e.space.as_ref())
            .and_then(|s| s.plane_picked.as_ref());
        let chosen = planes
            .iter()
            .find(|p| Some(&p.name) == picked)
            .copied()
            .unwrap_or(first);
        Some(SpacePlane {
            object: chosen.standard.is_none().then(|| chosen.name.clone()),
            label: chosen.kept_label.clone(),
            frame: chosen.frame,
        })
    }

    /// The one face of the model a 3D sketch has selected (to hold a curve's
    /// end to), by its object and element: what Normal To looks square at
    /// there.
    pub(crate) fn space_face_selected(
        &self,
    ) -> Option<(cad_core::ids::ObjectName, cad_core::ids::ElementName)> {
        let e = self.editor.as_ref()?;
        let sp = e.space.as_ref()?;
        let [SketchItem::Point { geo, .. }] = e.selection.as_slice() else {
            return None;
        };
        let u = sp.underlay.get(underlay_index(*geo)?)?;
        matches!(u.space, Some(SpaceShape::Face))
            .then(|| (u.source.object.clone(), u.source.element.clone()))
    }

    /// The lens the view looks through now; `plane`, the plane it is normal to.
    pub fn lens_now(&self, plane: Option<SpacePlane>) -> Lens {
        let eye = matches!(self.camera.projection, Projection::Perspective { .. })
            .then(|| self.camera.eye().to_array());
        if let Some(plane) = plane {
            return Lens {
                frame: plane.frame,
                eye,
                plane: Some(plane),
            };
        }
        let n = self.camera.direction();
        let up = if self.camera.up.cross(n).length_squared() > 1e-9 {
            self.camera.up
        } else {
            n.any_orthonormal_vector()
        };
        let x = up.cross(n).normalize();
        let y = n.cross(x);
        // through what is looked at, the world's origin seen at its own
        let o = n * self.camera.target.dot(n);
        Lens {
            frame: [o.to_array(), x.to_array(), y.to_array(), n.to_array()],
            eye,
            plane: None,
        }
    }

    /// Where a snap puts a point in space: on what it snapped to.
    fn snapped_place(&self, snap: &Snap, q: Point2) -> Option<Point3> {
        let e = self.editor.as_ref()?;
        let sp = e.space.as_ref()?;
        let underlay =
            |g| underlay_index(g).and_then(|k| sp.underlay.get(k).and_then(|u| u.space.as_ref()));
        match snap.kind {
            SnapKind::Origin => Some([0.0; 3]),
            SnapKind::Point { geo, pos } => match underlay(geo) {
                Some(shape) => {
                    let points = shape.points();
                    match pos {
                        PointPos::End => points.last().copied(),
                        PointPos::Mid => on_shape_at(shape, &sp.lens, q),
                        _ => points.first().copied(),
                    }
                }
                None => cad_gcs::point_now(&sp.truth, GeoRef { geo, pos }),
            },
            SnapKind::OnCurve { geo } | SnapKind::Quadrant { geo, .. } => {
                let shape = underlay(geo).or_else(|| shape_of(&sp.truth, geo))?;
                on_shape_at(shape, &sp.lens, q)
            }
            _ => None,
        }
    }

    /// As deep as what is nearest `q` on the screen: the last point placed,
    /// else the sketch's or the model's nearest point, else the origin.
    fn nearby(&self, q: Point2) -> Point3 {
        let Some(sp) = self.editor.as_ref().and_then(|e| e.space.as_ref()) else {
            return [0.0; 3];
        };
        if let Some(c) = sp.clicks.last() {
            return c.place;
        }
        let shapes = sp
            .truth
            .space
            .iter()
            .flat_map(|s| s.geometry.iter())
            .chain(sp.underlay.iter().filter_map(|u| u.space.as_ref()));
        let mut best: Option<(f64, Point3)> = None;
        for shape in shapes {
            for p in shape.points() {
                let s = sp.lens.to_sketch(p);
                let d = (s[0] - q[0]).hypot(s[1] - q[1]);
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, p));
                }
            }
        }
        best.map_or([0.0; 3], |(_, p)| p)
    }

    /// Where a click at pixel `(x, y)`, the sketcher's `q`, comes down. `hold`, to
    /// what it comes down on: off, it lands there and is free to leave (⌘ held,
    /// which stops every automatic relation).
    #[allow(clippy::too_many_arguments)]
    fn land(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        q: Point2,
        snap: Option<Snap>,
        hold: bool,
    ) -> Click {
        let lens = self
            .editor
            .as_ref()
            .and_then(|e| e.space.as_ref())
            .map(|s| &s.lens);
        let done = |place: Point3, face: Option<ElementRef>| Click { at: q, place, face };
        if let Some(place) = snap.as_ref().and_then(|s| self.snapped_place(s, q)) {
            return done(place, None);
        }
        let Some(lens) = lens else {
            return done([q[0], q[1], 0.0], None);
        };
        if lens.plane.is_some() {
            return done(lens.on_lens(q), None);
        }
        if let Some(hit) = cad_render::raypick::pick_face(&self.scene, &self.camera, x, y, w, h) {
            let (origin, dir) = self.camera.ray(x, y, w, h);
            let at = origin + dir * hit.depth;
            let face = hit.id.element_name().filter(|_| hold).and_then(|element| {
                Some(ElementRef {
                    object: self.scene.name_for(hit.id.slot)?.clone(),
                    element,
                })
            });
            return done(at.to_array(), face);
        }
        done(lens.as_deep_as(q, self.nearby(q)), None)
    }

    /// The model's face under pixel `(x, y)` and its normal there, as the view
    /// sees the part: from where that pixel's ray and two beside it meet the face
    /// (a Bridge's end on a face; the engine's solve then
    /// holds it to the face itself).
    pub(crate) fn face_under(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    ) -> Option<cad_sketch::tools::OnFace> {
        use cad_render::raypick::pick_face;
        let hit = pick_face(&self.scene, &self.camera, x, y, w, h)?;
        let element = hit.id.element_name()?;
        let object = self.scene.name_for(hit.id.slot)?.clone();
        let at = |px: f64, py: f64| -> Option<DVec3> {
            let other = pick_face(&self.scene, &self.camera, px, py, w, h)?;
            (other.id == hit.id).then(|| {
                let (o, d) = self.camera.ray(px, py, w, h);
                o + d * other.depth
            })
        };
        let p = at(x, y)?;
        const STEP: f64 = 3.0;
        let across = at(x + STEP, y)
            .map(|q| q - p)
            .or_else(|| at(x - STEP, y).map(|q| p - q))?;
        let down = at(x, y + STEP)
            .map(|q| q - p)
            .or_else(|| at(x, y - STEP).map(|q| p - q))?;
        let mut n = across.cross(down);
        if n.length_squared() < 1e-24 {
            return None;
        }
        n = n.normalize();
        // out toward the eye, as a face seen is
        let (_, ray) = self.camera.ray(x, y, w, h);
        if n.dot(ray) > 0.0 {
            n = -n;
        }
        Some(cad_sketch::tools::OnFace {
            face: ElementRef { object, element },
            place: p.to_array(),
            normal: n.to_array(),
        })
    }

    /// Every 3D sketch as this view sees it, and the one open.
    fn relens(&mut self) {
        // the plane Normal To looked at, until the view settles facing
        // elsewhere: not while it turns to it
        if self.anim.is_none()
            && self.looked_at.as_ref().is_some_and(|p| {
                DVec3::from_array(p.frame[3])
                    .dot(self.camera.direction())
                    .abs()
                    < NORMAL
            })
        {
            self.looked_at = None;
        }
        // the part's own, and those other parts offer it
        let offered = self.context.as_ref().map(|c| &c.sketches);
        let any = self
            .sketches
            .values()
            .chain(offered.into_iter().flat_map(|o| o.values()))
            .any(|(s, _)| s.space.is_some());
        let open = self.editor.as_ref().is_some_and(|e| e.space.is_some());
        if !any && !open {
            return;
        }
        if any {
            let lens = self.lens_now(None);
            let frame = lens.frame.map(DVec3::from_array);
            let offered = self.context.as_mut().map(|c| &mut c.sketches);
            for (state, at) in self
                .sketches
                .values_mut()
                .chain(offered.into_iter().flat_map(|o| o.values_mut()))
            {
                if state.space.is_some() && *at != frame {
                    *state = lens.seen(state);
                    *at = frame;
                }
            }
        }
        // a 3D sketch a feature being edited uses
        if self.pane_sketches.iter().any(|p| p.editor.space.is_some()) {
            let lens = self.lens_now(self.view_plane());
            let frame = lens.frame.map(DVec3::from_array);
            for p in &mut self.pane_sketches {
                if p.editor.space.is_some() {
                    p.editor.relens(lens.clone());
                    p.frame = frame;
                }
            }
        }
        if open {
            let lens = self.lens_now(self.view_plane());
            let frame = lens.frame.map(DVec3::from_array);
            if let Some(e) = self.editor.as_mut() {
                e.relens(lens);
            }
            // the sketch at work's frame: the one open's, or the Curves'
            // session in Freeform
            let session = match &mut self.mode {
                Mode::Sketch(s) => Some(s),
                _ => self.curves_session.as_mut(),
            };
            if let Some(s) = session {
                s.frame = frame;
                s.orienting = false;
            }
        }
    }
}

impl AppState {
    /// 3D sketches seen as the view now looks: every render, and before the
    /// pointer asks where it is. Nothing to do without one.
    pub fn relens(&mut self) {
        if let Some(d) = self.active_mut() {
            d.relens();
        }
    }

    /// 3D Sketch: nothing to pick first, a Spline ready to draw.
    pub(crate) fn start_space_sketch(&mut self) {
        if self.refuse_beside_tool() {
            return;
        }
        let Some(d) = self.active_mut() else { return };
        if d.state.part.is_none() {
            self.say(words::THIS_DOCUMENT_HAS_NO_PART_TO, true);
            return;
        }
        let n = d
            .state
            .objects
            .values()
            .filter_map(|o| o.label.strip_prefix("3D Sketch")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        // a name the app gives stays English, as Sketch1
        let label = words::_3d_sketch_n(&(n + 1)).english();
        let frame = d.lens_now(None).frame.map(DVec3::from_array);
        d.selection.clear();
        d.hover = None;
        d.saved.sketch = None;
        d.mode = Mode::Sketch(SketchSession {
            sketch: None,
            label: label.clone(),
            plane: None,
            frame,
            is_new: true,
            tool: Some(crate::app_state::SketchTool::Spline),
            orienting: false,
            closing: false,
            geometry_count: 0,
            dof: 0,
            changed: false,
            viewing: false,
        });
        let doc = d.id;
        self.open_sketch_in_kernel(doc, psketch::SketchSupport::Space, label);
    }

    /// A plane clicked in the tree in a 3D sketch: the one Normal To goes to and
    /// what is drawn then lands on. Clicked again, no longer.
    pub(crate) fn space_pick_plane(&mut self, name: cad_core::ids::ObjectName) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        if d.plane_of(&name).is_none() {
            return false;
        }
        let Some(sp) = d.editor.as_mut().and_then(|e| e.space.as_mut()) else {
            return false;
        };
        sp.plane_picked = (sp.plane_picked.as_ref() != Some(&name)).then_some(name);
        true
    }

    /// The model's face under the pointer, kept while the Bridge runs in a 3D
    /// sketch, for an end it puts on a face.
    pub(crate) fn space_face_under(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let bridging = self.sketch_editor().is_some_and(|e| {
            e.space.is_some() && e.tool_kind() == Some(crate::app_state::SketchTool::Bridge)
        });
        if !bridging {
            return;
        }
        self.relens();
        let Some(d) = self.active_mut() else { return };
        let face = d.face_under(x, y, w, h);
        if let Some(sp) = d.editor.as_mut().and_then(|e| e.space.as_mut()) {
            sp.face_under = face;
        }
    }

    /// A tool's click about to come down in a 3D sketch: where it lands.
    pub(crate) fn space_click(&mut self, x: f64, y: f64, w: f64, h: f64, mods: Mods) {
        self.relens();
        let placing = self
            .sketch_editor()
            .is_some_and(|e| e.space.is_some() && e.tool.is_some() && e.box_picks().is_none());
        if !placing {
            return;
        }
        let Some((e, p, _)) = self.editor_picking(x, y, w, h, mods) else {
            return;
        };
        e.pointer_move(p, mods);
        let snap = e.snap;
        let q = snap.map_or(p, |s| s.point);
        let Some(d) = self.active_mut() else { return };
        let click = d.land(x, y, w, h, q, snap.filter(Snap::is_relational), !mods.cmd);
        if let Some(sp) = d.editor.as_mut().and_then(|e| e.space.as_mut()) {
            sp.clicks.push(click);
        }
    }

    /// A click on a face of the model, with no tool and nothing of the sketch
    /// there: it joins the selection, to hold a curve's end to.
    pub(crate) fn space_pick_face(&mut self, x: f64, y: f64, w: f64, h: f64, mods: Mods) -> bool {
        // where the selection filter lets faces through
        let free = self.sketch_editor().is_some_and(|e| {
            e.space.is_some()
                && e.tool.is_none()
                && matches!(
                    e.mode,
                    crate::sketch_edit::EditMode::Select
                        | crate::sketch_edit::EditMode::Relation { .. }
                )
                && e.picking_filter().is_none_or(|f| f.faces)
        });
        if !free {
            return false;
        }
        let Some((e, p, _)) = self.editor_picking(x, y, w, h, mods) else {
            return false;
        };
        if e.hit(p).is_some() {
            return false;
        }
        let Some((object, element)) = self.face_pick(x, y, w, h) else {
            return false;
        };
        let Some(e) = self.active_mut().and_then(|d| d.editor.as_mut()) else {
            return false;
        };
        let Some(item) = e.face_item(ElementRef {
            object: object.clone(),
            element: element.clone(),
        }) else {
            return false;
        };
        e.select(vec![item], mods.shift);
        self.keep_lit(item, Some((object, element)));
        self.after_sketch_input();
        true
    }

    /// What a 3D sketch shows the gizmo on: the point or curve selected, or
    /// several, which a drag of it moves together (the first dragged, the
    /// rest along: `Editor::begin_drag`), the gizmo at their middle.
    pub(crate) fn space_gizmo_item(d: &OpenDocument) -> Option<GizmoOn> {
        let e = d.editor.as_ref()?;
        let sp = e.space.as_ref()?;
        // nothing to drag in one only looked at
        if e.read_only
            || e.tool.is_some()
            || !matches!(e.mode, crate::sketch_edit::EditMode::Select)
        {
            return None;
        }
        let own = |item: &SketchItem| -> Option<GeoRef> {
            let r = match *item {
                SketchItem::Point { geo, pos } if geo.0 >= 0 => GeoRef { geo, pos },
                SketchItem::Edge { geo } if geo.0 >= 0 => GeoRef {
                    geo,
                    pos: PointPos::None,
                },
                _ => return None,
            };
            (!matches!(shape_of(&sp.truth, r.geo), Some(SpaceShape::Face) | None)).then_some(r)
        };
        let refs: Vec<(SketchItem, GeoRef)> = e
            .selection
            .iter()
            .filter_map(|i| own(i).map(|r| (*i, r)))
            .collect();
        // all of it the sketch's own, else nothing to move it by
        if refs.is_empty() || refs.len() != e.selection.len() {
            return None;
        }
        let (item, first) = refs[0];
        let at = DVec3::from_array(cad_gcs::point_now(&sp.truth, first)?);
        let middle = match refs.len() {
            1 => at,
            _ => {
                let model = cad_sketch::SketchModel::new(sp.truth.clone());
                let whole: Vec<_> = refs
                    .iter()
                    .filter(|(_, r)| r.pos == PointPos::None)
                    .map(|(_, r)| r.geo)
                    .collect();
                let points: Vec<_> = refs
                    .iter()
                    .filter(|(_, r)| r.pos != PointPos::None)
                    .map(|(_, r)| *r)
                    .collect();
                DVec3::from_array(cad_sketch::space_transform::middle(
                    &model, &whole, &points,
                )?)
            }
        };
        Some(GizmoOn { item, at, middle })
    }
}

/// What a 3D sketch's gizmo moves: `item`, at `at`, dragged (the rest of
/// the selection along); the gizmo shown at `middle`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GizmoOn {
    pub item: SketchItem,
    pub at: DVec3,
    pub middle: DVec3,
}

/// A new 3D edit of what was opened: `state` as the engine holds it.
pub(crate) fn space_edit(state: &SketchState, lens: Lens) -> SpaceEdit {
    let mut edit = SpaceEdit {
        lens,
        truth: state.clone(),
        clicks: vec![],
        since: 0,
        underlay: vec![],
        underlay_stale: false,
        to3: None,
        on_planes: vec![],
        plane_picked: None,
        face_under: None,
    };
    edit.see_on_planes();
    edit
}
