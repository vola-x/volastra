//! The sketches a feature being edited uses, their dimensions shown in the
//! view and changed there by a double-click, the feature's pane open. Dimensions only: no drawing
//! tools, no relations, nothing selected or dragged.
//!
//! Each sketch has an editor of its own, a sketch's editor as it is, which
//! reads the typed value and asks for the step; what it asks goes inside the
//! running tool's step (`feature_edit::Request::Sketch`) and the tool builds
//! again after it, so a dimension is previewed, held back and stopped as any
//! value of the tool's is, OK keeps both as one Undo step and Cancel puts
//! both back.

use super::{AppState, KernelReply, Mode, OpenDocument, Regions, block};
use crate::sketch_edit::{AfterApply, Editor, Request, Snaps};
use crate::value_field::ValueField;
use cad_core::ids::{DocId, ObjectName};
use cad_protocol::methods::sketch as psketch;
use cad_protocol::sketch::{ConstraintId, Geometry, SketchOp, SketchState};
use cad_sketch::items::SketchItem;
use cad_words::ui::app_pane_sketches as words;
use glam::DVec3;

/// A sketch whose dimensions show while a feature that uses it is edited.
pub struct PaneSketch {
    pub name: ObjectName,
    pub frame: [DVec3; 4],
    pub editor: Editor,
    /// The sketches as they had come when its state was taken
    /// (`OpenDocument::sketches_came`).
    came: u64,
    /// The dimension last typed and its field, until the sketch takes it: a
    /// value it cannot take opens the field again, saying why.
    typed: Option<(ConstraintId, ValueField)>,
    /// Why a dimension double-clicked did not open, said under it until the
    /// next press.
    pub note: Option<(ConstraintId, cad_words::Text)>,
}

impl PaneSketch {
    /// Its dimension's field is open.
    pub fn typing(&self) -> bool {
        self.editor.dim_edit.is_some()
    }

    /// What is typed is applied, or the field says why not; `true` where a
    /// field was open.
    fn enter(&mut self) -> bool {
        let Some(edit) = self.editor.dim_edit.clone() else {
            return false;
        };
        self.editor.enter();
        self.sent(edit.constraint, edit.field);
        true
    }

    /// A click anywhere: what is typed is applied; one that is not a value
    /// goes, the dimension keeping its own, as in the sketcher.
    fn commit(&mut self) -> bool {
        let Some(edit) = self.editor.dim_edit.clone() else {
            return false;
        };
        self.editor.commit_typing();
        self.sent(edit.constraint, edit.field);
        true
    }

    fn sent(&mut self, id: ConstraintId, field: ValueField) {
        if self.editor.dim_edit.is_none() {
            // what a build waits on is not the field's selection
            self.editor.selection.clear();
            self.typed = Some((id, field));
        }
    }
}

/// What the engine said of a sketch's step asked from a feature's pane.
pub struct PaneReply {
    pub sketch: ObjectName,
    pub name: cad_words::StepName,
    pub then: AfterApply,
    /// The sketch as it is now and its closed regions, worked out off the
    /// UI thread, or why it could not be.
    pub result: Result<Box<(psketch::ApplyResult, Regions)>, (cad_words::Text, Option<String>)>,
}

impl std::fmt::Debug for PaneReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            words::name_of_sketch(self.name.said(), &self.sketch)
        )
    }
}

/// Asks the engine for `ops` of `sketch` inside the transaction open, begun
/// first as `begin` where the tool had not.
pub(super) fn ask(
    k: &cad_kernel::KernelClient,
    doc: DocId,
    begin: Option<cad_words::StepName>,
    sketch: ObjectName,
    name: cad_words::StepName,
    ops: Vec<SketchOp>,
    then: AfterApply,
) -> KernelReply {
    let done = block(async {
        if let Some(label) = begin {
            k.transaction_begin(doc, label).await?;
        }
        k.sketch_apply(psketch::ApplyParams {
            doc,
            sketch: sketch.clone(),
            name: name.clone(),
            ops,
            scope: cad_protocol::methods::feature::Scope::Feature,
        })
        .await
    });
    KernelReply::PaneSketch {
        doc,
        reply: Box::new(PaneReply {
            sketch,
            name,
            then,
            result: match done {
                Ok(r) => {
                    let regions = Regions::find_offered(&r.state);
                    Ok(Box::new((r, regions)))
                }
                Err(e) => Err((crate::app_state::human_text(&e), e.detail())),
            },
        }),
    }
}

impl OpenDocument {
    /// The regions of `sketch` the tool had lost before it opened and the sketch
    /// has again, held as a click on each would hold it
    /// (`OnContract::lost_regions_back`). `true` when one came back.
    fn lost_regions_back(&mut self, sketch: &ObjectName) -> bool {
        // (apart from the document, which says what each is)
        let Some(mut t) = self.feature_tool.take() else {
            return false;
        };
        let again = |at: [f64; 2]| {
            let n = self.regions.get(sketch)?.at(at)?;
            let region = cad_protocol::methods::feature::ElementRef {
                object: sketch.clone(),
                element: super::region_named(Some(n)),
            };
            let mut pick = crate::tool_bind::pick_of(self, &region)?;
            pick.inside = Some(at);
            Some(pick)
        };
        let back = t
            .contract
            .as_mut()
            .is_some_and(|on| on.lost_regions_back(sketch, again));
        self.feature_tool = Some(t);
        back
    }

    /// The sketches whose dimensions show now: those the feature being edited
    /// is built from, on its contract what its boxes hold now (one taken out
    /// still shows, to click back, its dimensions not), and the sketch a hole
    /// keeps its places in ([`Self::places_sketch`]). None in Freeform,
    /// which has no sketches, nor while a feature is being made.
    fn pane_sketch_names(&self) -> Vec<ObjectName> {
        let Some(t) = self
            .feature_tool
            .as_ref()
            .filter(|t| t.editing.is_some() && t.feature.is_some())
        else {
            return vec![];
        };
        if self.is_free() || !matches!(self.mode, Mode::Model) {
            return vec![];
        }
        let from = t
            .contract
            .as_ref()
            .map(|on| on.built_from(&crate::tool_bind::options_of(t)));
        let places = self.places_sketch();
        self.sketches
            .keys()
            .filter(|n| match &from {
                Some(from) => from.contains(*n) || places == Some(*n),
                None => self.tool_uses_sketch(n),
            })
            .cloned()
            .collect()
    }

    /// The sketch the hole being edited keeps its places in, where they were
    /// clicked on a face (the engine's `hole_positions`): under it in the tree,
    /// and no pick of its box, which holds the places.
    fn places_sketch(&self) -> Option<&ObjectName> {
        let t = self.feature_tool.as_ref()?;
        let name = t.feature.as_ref()?;
        t.op.as_ref()
            .filter(|o| o.kind() == crate::feature_ops::OpKind::Hole)?;
        let clicked = |p: &cad_tools::Pick| p.element == cad_tools::Element::Place;
        if !t
            .contract
            .as_ref()?
            .inputs
            .of("positions")
            .iter()
            .any(clicked)
        {
            return None;
        }
        let part = self.state.part.as_ref()?;
        let hole = part.features.iter().find(|f| &f.name == name)?;
        hole.children.iter().find(|c| self.is_sketch(c))
    }

    /// The places of the hole being edited moved to where `sketch`, its own,
    /// has their points now, `was` before: each is the place of its point by
    /// where it was, as a dimension moves points and never numbers them anew.
    /// Left where they were, the next build would take the points moved away
    /// for places not wanted, and their dimensions with them.
    fn places_follow(&mut self, sketch: &ObjectName, was: &SketchState) {
        if self.places_sketch() != Some(sketch) {
            return;
        }
        let Some((now, [o, x, y, _])) = self.sketches.get(sketch) else {
            return;
        };
        let point = |g: &Geometry| match g {
            Geometry::Point { at } | Geometry::Circle { center: at, .. } => {
                Some(*o + *x * at[0] + *y * at[1])
            }
            _ => None,
        };
        let moved: Vec<(DVec3, DVec3)> = was
            .geometry
            .iter()
            .filter(|g| !g.construction)
            .filter_map(|g| {
                let then = now.geometry.iter().find(|n| n.id == g.id)?;
                Some((point(&g.geometry)?, point(&then.geometry)?))
            })
            .collect();
        let Some(t) = self.feature_tool.as_mut() else {
            return;
        };
        let Some(on) = t.contract.as_mut() else {
            return;
        };
        let places = on.inputs.of("positions").iter().map(|p| {
            let near = |(from, _): &&(DVec3, DVec3)| {
                crate::tool_bind::place_point(p).is_some_and(|q| q.distance(*from) < 1e-4)
            };
            match moved.iter().find(near) {
                Some((_, to)) => crate::tool_bind::place_moved(p, *to),
                None => p.clone(),
            }
        });
        let places = places.collect();
        on.inputs.set("positions", places);
        crate::tool_bind::sync(t);
    }

    /// The editors of the sketches whose dimensions show, made, kept up with
    /// what came of the model, and let go with the tool.
    pub(crate) fn sync_pane_sketches(&mut self, snaps: Snaps) {
        let names = self.pane_sketch_names();
        if names.is_empty() && self.pane_sketches.is_empty() {
            return;
        }
        self.sync_pane_editors(names, snaps);
        let any = self
            .pane_sketches
            .iter()
            .any(|p| p.editor.dimensions().next().is_some());
        if let Some(t) = self.feature_tool.as_mut() {
            t.dimensions = any;
        }
    }

    fn sync_pane_editors(&mut self, names: Vec<ObjectName>, snaps: Snaps) {
        self.pane_sketches.retain(|p| names.contains(&p.name));
        // where a dimension never moved is drawn goes by the zoom
        let px = self.camera.units_per_pixel(900.0);
        for p in &mut self.pane_sketches {
            p.editor.px = px;
        }
        let came = self.sketches_came;
        for name in names {
            let Some((state, frame)) = self.sketches.get(&name) else {
                continue;
            };
            let at = self.pane_sketches.iter().position(|p| p.name == name);
            match at {
                Some(i) => {
                    let p = &self.pane_sketches[i];
                    if p.came == came || p.typing() || p.editor.busy() {
                        continue;
                    }
                    if p.editor.truth() == state {
                        self.pane_sketches[i].came = came;
                        continue;
                    }
                }
                None => {}
            }
            let (editor, frame) = self.editor_for(state, *frame, snaps);
            let made = PaneSketch {
                name,
                frame,
                editor,
                came,
                typed: None,
                note: None,
            };
            match at {
                Some(i) => self.pane_sketches[i] = made,
                None => self.pane_sketches.push(made),
            }
        }
    }

    /// Whether sketch `name`'s dimensions show in full: one sketch's always,
    /// of several the one the pointer is on and the one a dimension of which
    /// is open or says why it is not. The others are faint, and open all the
    /// same.
    pub fn pane_full(&self, p: &PaneSketch) -> bool {
        if p.typing() || p.note.is_some() {
            return true;
        }
        let shown = |p: &&PaneSketch| p.editor.dimensions().next().is_some();
        self.pane_sketches.iter().filter(shown).count() < 2 || self.pane_pointed() == Some(&p.name)
    }

    /// The sketch the pointer is on, of those whose dimensions show: one of
    /// its values, its row in the pane or the tree, else where it is drawn.
    fn pane_pointed(&self) -> Option<&ObjectName> {
        let ours = |n: &&ObjectName| self.pane_sketches.iter().any(|p| &p.name == *n);
        self.pane_sketches
            .iter()
            .find(|p| p.editor.hover_widget.is_some())
            .map(|p| &p.name)
            .or(self.row_sketch().filter(ours))
            .or(self.hover.as_ref().filter(ours))
            .or(self
                .hover_element
                .as_ref()
                .map(|(object, _)| object)
                .filter(ours))
            .or(self.pane_point.as_ref().filter(ours))
    }

    /// The sketch of what the row pointed at in the pane stands for.
    fn row_sketch(&self) -> Option<&ObjectName> {
        let t = self.feature_tool.as_ref()?;
        let picks = t.contract.as_ref()?;
        let picks = picks.pointed_picks(&crate::tool_bind::options_of(t));
        crate::tool_model::sketch_under(picks.first()?)
    }

    /// The sketch drawn under a pixel of a `w` x `h` view, of those whose
    /// dimensions show: a curve or point of it, else the nearest of those
    /// whose closed regions the pixel is in.
    fn pane_sketch_at(&self, x: f64, y: f64, w: f64, h: f64) -> Option<ObjectName> {
        let among = self.pane_sketches.iter().map(|p| p.name.clone()).collect();
        if let Some((_, name, ..)) = self.sketch_drawn_at(&among, x, y, w, h) {
            return Some(name);
        }
        let (origin, dir) = self.camera.ray(x, y, w, h);
        let inside = |p: &&PaneSketch| {
            let (state, [o, ex, ey, n]) = self.sketches.get(&p.name)?;
            // a 3D sketch has no regions
            if state.space.is_some() || dir.dot(*n).abs() < 1e-9 {
                return None;
            }
            let t = (*o - origin).dot(*n) / dir.dot(*n);
            let at = origin + dir * t - *o;
            let regions = self.regions.get(&p.name)?;
            regions.at([at.dot(*ex), at.dot(*ey)]).map(|_| t)
        };
        self.pane_sketches
            .iter()
            .filter_map(|p| Some((inside(&p)?, &p.name)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, name)| name.clone())
    }

    /// The sketch to go to where none of those whose dimensions show is in a
    /// `w` x `h` view: the nearest one to it, and which way it is from the
    /// view's middle, pixels right and down.
    pub fn pane_out_of_view(&self, w: f64, h: f64) -> Option<(&ObjectName, (f64, f64))> {
        let view = self.camera.projector(w, h);
        let (right, up, _) = self.camera.basis();
        let upp = self.camera.units_per_pixel(h);
        let mut nearest: Option<(f64, &ObjectName, (f64, f64))> = None;
        for p in &self.pane_sketches {
            let (state, [o, x, y, _]) = self.sketches.get(&p.name)?;
            let at = |q: &cad_sketch::Point2| *o + *x * q[0] + *y * q[1];
            let (mut sum, mut n) = (DVec3::ZERO, 0.0);
            for g in &state.geometry {
                let line = crate::viewport_scene::polyline(&g.geometry, upp);
                let seen: Vec<Option<(f64, f64)>> =
                    line.iter().map(|q| view.project(at(q))).collect();
                let shows = match seen.as_slice() {
                    [Some(p)] => segment_shows(*p, *p, w, h),
                    _ => seen.windows(2).any(|s| match s {
                        [Some(a), Some(b)] => segment_shows(*a, *b, w, h),
                        _ => false,
                    }),
                };
                if shows {
                    return None;
                }
                for q in &line {
                    sum += at(q);
                    n += 1.0;
                }
            }
            if n == 0.0 {
                continue;
            }
            // by the camera's own axes: one behind a perspective camera has
            // no pixel
            let to = sum / n - self.camera.target;
            let way = (to.dot(right) / upp, -to.dot(up) / upp);
            let far = way.0.hypot(way.1);
            if nearest.as_ref().is_none_or(|(f, ..)| far < *f) {
                nearest = Some((far, &p.name, way));
            }
        }
        nearest.map(|(_, name, way)| (name, way))
    }

    /// A dimension's field is open in a feature's pane's sketch: the keys are
    /// its own until it closes.
    pub fn pane_typing(&self) -> Option<&PaneSketch> {
        self.pane_sketches.iter().find(|p| p.typing())
    }

    fn pane_typing_mut(&mut self) -> Option<&mut PaneSketch> {
        self.pane_sketches.iter_mut().find(|p| p.typing())
    }

    pub(crate) fn pane_editor(&self) -> Option<&Editor> {
        self.pane_typing().map(|p| &p.editor)
    }

    pub(crate) fn pane_editor_mut(&mut self) -> Option<&mut Editor> {
        self.pane_typing_mut().map(|p| &mut p.editor)
    }

    /// The tool ends: kept, its sketches are as they are; cancelled, as they
    /// were before it changed them.
    pub(crate) fn end_pane_sketches(&mut self, kept: bool) {
        let before = std::mem::take(&mut self.pane_before);
        self.pane_sketches.clear();
        self.pane_point = None;
        if kept || before.is_empty() {
            return;
        }
        for (name, (state, frame, regions)) in before {
            // not the state the engine's key names: asked again
            self.sketch_keys.remove(&name);
            match regions {
                Some(r) => self.regions.insert(name.clone(), r),
                None => self.regions.remove(&name),
            };
            self.sketches.insert(name, (state, frame));
        }
        self.sketches_came += 1;
    }
}

/// Whether any of the line from `a` to `b` is in a `w` x `h` view
/// (Liang-Barsky).
fn segment_shows(a: (f64, f64), b: (f64, f64), w: f64, h: f64) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (d, room) in [(-dx, a.0), (dx, w - a.0), (-dy, a.1), (dy, h - a.1)] {
        if d.abs() < 1e-9 {
            if room < 0.0 {
                return false;
            }
        } else if d < 0.0 {
            from = from.max(room / d);
        } else {
            to = to.min(room / d);
        }
    }
    from <= to
}

/// A sketch as it was before a feature's pane changed it: its state, plane
/// and closed regions.
pub type Before = (SketchState, [DVec3; 4], Option<Regions>);

impl AppState {
    /// `feature.edit_dimension`, a double-click on a dimension's value:
    /// {sketch, constraint}. One that follows a variable opens on its
    /// expression, one that varies by configuration says where it is changed,
    /// a reference says it reads the geometry.
    pub(super) fn pane_edit_dimension(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        let id = args
            .get("constraint")
            .and_then(serde_json::Value::as_u64)
            .ok_or(cad_words::Text::from(words::WHICH_DIMENSION))?;
        let sketch = args
            .get("sketch")
            .and_then(serde_json::Value::as_str)
            .ok_or(cad_words::Text::from(words::WHICH_SKETCH))?;
        // one typed elsewhere is applied, as a click anywhere applies it
        self.commit_typing();
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        let Some(p) = d
            .pane_sketches
            .iter_mut()
            .find(|p| p.name.as_str() == sketch)
        else {
            return Err(words::EDIT_A_FEATURE_THAT_USES_THE.into());
        };
        let id = ConstraintId(id as u32);
        let driving = p.editor.constraint(id).is_none_or(|c| c.driving);
        p.editor.edit_dimension(id);
        if p.editor.dim_edit.is_none() {
            p.editor.selection.clear();
            let said = p.editor.take_messages().into_iter().next_back();
            p.note = match driving {
                true => said.map(|(text, _)| (id, text)),
                false => Some((id, words::A_REFERENCE_DIMENSION_READS_THE_GEOMETRY.into())),
            };
        }
        Ok(())
    }

    /// What is typed in a pane's dimension is applied (a click anywhere).
    pub(super) fn commit_pane_typing(&mut self) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let noted = d.pane_sketches.iter_mut().any(|p| p.note.take().is_some());
        let Some(p) = d.pane_typing_mut() else {
            return noted;
        };
        p.commit();
        self.flush_pane_sketches();
        true
    }

    /// The status bar's line while a pane's dimension is typed.
    pub(super) fn pane_hint(&self) -> Option<String> {
        use cad_protocol::sketch::ConstraintKind as K;
        let e = self.active()?.pane_editor()?;
        let c = e.constraint(e.dim_edit.as_ref()?.constraint)?;
        // the message's choice
        let what = match c.kind {
            K::Radius => "radius",
            K::Diameter => "diameter",
            K::Angle => "angle",
            _ => "distance",
        };
        Some(words::type_the_what_applies_esc_cancels(&what).to_string())
    }

    /// A key while a pane's dimension is typed: its own, whatever it is the
    /// tool's for. `None` with no field open.
    pub(super) fn pane_dimension_key(&mut self, key: &str, ch: Option<char>) -> Option<bool> {
        let p = self.active_mut()?.pane_typing_mut()?;
        let used = match key {
            "enter" => p.enter(),
            // one field: it stays in it
            "tab" => true,
            "backspace" => p.editor.backspace(),
            "delete" => p.editor.delete_forward(),
            "escape" => {
                p.editor.dim_edit = None;
                p.editor.selection.clear();
                true
            }
            _ => match ch {
                Some(c) if !c.is_control() => p.editor.type_char(c),
                _ => false,
            },
        };
        self.flush_pane_sketches();
        Some(used)
    }

    /// The dimension a widget of the view is over, of a pane's sketch.
    pub fn pane_hover(&mut self, sketch: &ObjectName, item: Option<SketchItem>) -> bool {
        let Some(p) = self
            .active_mut()
            .and_then(|d| d.pane_sketches.iter_mut().find(|p| &p.name == sketch))
        else {
            return false;
        };
        if p.editor.hover_widget == item {
            return false;
        }
        p.editor.hover_widget = item;
        true
    }

    /// `view.go_to_sketch` {sketch}: the view moves to a sketch, as Zoom to
    /// Selection moves it to what is selected.
    pub(super) fn go_to_sketch(
        &mut self,
        args: &serde_json::Value,
        now: std::time::Instant,
    ) -> Result<(), cad_words::Text> {
        let name = args
            .get("sketch")
            .and_then(serde_json::Value::as_str)
            .map(ObjectName::from)
            .ok_or(cad_words::Text::from(words::WHICH_SKETCH))?;
        let Some(d) = self.active_mut().filter(|d| d.is_sketch(&name)) else {
            return Err(words::THAT_SKETCH_IS_GONE.into());
        };
        let points = d.points_of(&cad_core::selection::SelectionItem {
            object: name,
            element: None,
        });
        let Some(first) = points.first().copied() else {
            return Err(words::THAT_SKETCH_IS_EMPTY.into());
        };
        let (min, max) = points
            .iter()
            .fold((first, first), |(a, b), p| (a.min(*p), b.max(*p)));
        let mut to = d.camera;
        to.fit(min, max);
        d.animate_to(to, super::SNAP_DURATION, now);
        Ok(())
    }

    /// The pointer at a pixel of the view (`None`: off it), while a feature
    /// with several sketches is edited: which is under it. `true` when the
    /// view must draw again.
    pub fn pane_point_at(&mut self, at: Option<(f64, f64, f64, f64)>) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let point = at
            .filter(|_| d.pane_sketches.len() > 1)
            .and_then(|(x, y, w, h)| d.pane_sketch_at(x, y, w, h));
        if d.pane_point == point {
            return false;
        }
        d.pane_point = point;
        true
    }

    /// What the panes' editors asked goes inside the tool's step, and it
    /// builds again; what they said is said.
    pub(crate) fn flush_pane_sketches(&mut self) {
        let mut said = vec![];
        let mut asked = false;
        for d in &mut self.documents {
            let mut asks: Vec<(ObjectName, cad_words::StepName, Vec<SketchOp>, AfterApply)> =
                vec![];
            for p in &mut d.pane_sketches {
                said.extend(p.editor.take_messages());
                for r in p.editor.take_requests() {
                    // a drag's step is never asked: nothing is dragged here
                    if let Request::Apply { name, ops, then } = r {
                        asks.push((p.name.clone(), name, ops, then));
                    }
                }
            }
            let places = d.places_sketch().cloned();
            for (sketch, name, ops, then) in asks {
                if !d.pane_before.contains_key(&sketch)
                    && let Some((state, frame)) = d.sketches.get(&sketch).cloned()
                {
                    let regions = d.regions.get(&sketch).cloned();
                    d.pane_before
                        .insert(sketch.clone(), (state, frame, regions));
                }
                if let Some(t) = d.feature_tool.as_mut() {
                    let places = places.as_ref() == Some(&sketch);
                    t.change_sketch(sketch, name, ops, then, places);
                    asked = true;
                }
            }
        }
        if asked {
            self.flush_feature();
        }
        if let Some((text, error)) = said.pop() {
            self.say(text, error);
        }
    }

    /// A pane's step came back: its sketch as it is now, or its field open
    /// again saying why the sketch did not take the value.
    pub(super) fn take_pane_reply(&mut self, doc: DocId, reply: PaneReply) {
        let PaneReply {
            sketch,
            name,
            then,
            result,
        } = reply;
        let Some(d) = self.doc_mut(doc) else { return };
        d.sketch_keys.remove(&sketch);
        // closed meanwhile (Cancel): as it was, and asked again with the model
        if !d.pane_sketches.iter().any(|p| p.name == sketch) {
            if let Some(t) = d.feature_tool.as_mut() {
                t.sketch_answered(false);
            }
            return;
        }
        let had = d.sketches.get(&sketch).cloned();
        if let (Ok(r), Some((was, frame))) = (&result, had) {
            // the document's copy follows, so its curves draw and its regions
            // pick where they are now; asked again with the next model
            // (a 3D sketch is seen anew at the next look)
            let at = match r.0.state.space {
                Some(_) => [DVec3::ZERO; 4],
                None => frame,
            };
            d.sketches.insert(sketch.clone(), (r.0.state.clone(), at));
            let before = d.regions.insert(sketch.clone(), r.1.clone());
            d.sketches_came += 1;
            if let Some(t) = d.feature_tool.as_mut() {
                t.regions_again(&sketch, before.as_ref(), &r.1);
            }
            d.places_follow(&sketch, &was);
        }
        let came = d.sketches_came;
        let Some(p) = d.pane_sketches.iter_mut().find(|p| p.name == sketch) else {
            return;
        };
        let undone = matches!(then, AfterApply::Restore | AfterApply::Amend);
        let mut refused: Option<cad_words::Text> = None;
        match result {
            Ok(r) => {
                let (r, _) = *r;
                p.came = came;
                p.editor
                    .applied(r.state, &r.new_geometry, &r.new_constraints, then);
                let errors: Vec<String> = p
                    .editor
                    .take_messages()
                    .into_iter()
                    .filter_map(|(text, error)| error.then_some(text.to_string()))
                    .collect();
                if !undone && let Some(text) = errors.into_iter().next_back() {
                    // the sketch solved no longer, or would shrink to
                    // nothing (its own words, what to do left out: here the
                    // value is what to change)
                    p.editor.take_back();
                    // its first sentence as it reads now: the catalogue has
                    // no message for it alone yet
                    refused = Some(cad_words::Text::verbatim(
                        text.split(". ").next().unwrap_or(&text).to_owned(),
                    ));
                }
            }
            Err((message, detail)) => {
                p.editor
                    .apply_failed(&name, &message, detail.as_deref(), then);
                p.editor.take_messages();
                p.editor.take_detail();
                refused = Some(message);
            }
        }
        let typed = p.typed.take();
        // (a value refused is put back: what it made of the sketch meanwhile
        // brings back nothing)
        let taken = refused.is_none();
        if let (Some(why), Some((id, mut field))) = (refused, typed) {
            field.error = Some(why);
            p.editor.reopen_dimension(id, field);
            // OK waited for the build: it does not finish on a value refused
            if let Some(t) = d.feature_tool.as_mut() {
                t.accept_after_build = false;
            }
        }
        let back = taken && d.lost_regions_back(&sketch);
        if back {
            d.contract_follows();
        }
        if let Some(t) = d.feature_tool.as_mut() {
            t.sketch_answered(back);
        }
        self.flush_pane_sketches();
        self.flush_feature();
    }
}
