//! Move, Rotate and Duplicate on what is selected: one key starts on the
//! selection at once, never a second way of moving. Bodies go through
//! Move/Copy Bodies (`feature.move_bodies`: its preview, the shared gizmo,
//! typed values, OK and Cancel, one step of the part's Undo, folding at OK in
//! Freeform), started as Translate or Rotate; Scale is Scale's own
//! (`feature.scale`). With nothing selected the tool opens waiting for bodies,
//! as every tool. Duplicate copies what is selected where it is and selects
//! the copy, nothing to drag (`AppState::duplicate`): bodies,
//! faces as surfaces, the Curves' own, and the model's edges and vertices
//! into the Curves. A body's faces and edges selected (not the body whole) are
//! moved, turned or scaled on it by the same tools, the faces round them
//! following (`OpenDocument::faces_to_move`); a point alone
//! says it is not built yet. The Curves' curves and points selected in Freeform go to their own
//! Move, Rotate and Scale on the same keys (`crate::curves_move`), standing and facing as Orientation and Pivot say
//! (W, V and Alt+V, `crate::transform_frame`). A child
//! module of `app_state`.

use super::*;
use crate::feature_ops::{Op, OpKind};
use cad_words::ui::app_transform as words;

impl AppState {
    /// Move, Rotate and Duplicate, and the last tool again
    /// (Space); `None` for any other command.
    pub(super) fn transform_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if id == "tool.repeat" {
            return Some(self.repeat_tool());
        }
        // Freestyle: by points clicked (`app_freestyle`)
        if let Some(result) = self.freestyle_command(id, args) {
            return Some(result);
        }
        // X, Y, Z, Shift and one, G and S: the pointer drives the gizmo
        // (`gizmo_use`)
        if let Some(result) = self.drive_command(id) {
            return Some(result);
        }
        if let Some(result) = self.transform_frame_command(id, args) {
            return Some(result);
        }
        if id == "transform.duplicate" {
            return Some(self.duplicate());
        }
        if let Some(result) = self.curves_fit_command(id, args) {
            return Some(result);
        }
        if let Some(result) = self.curves_move_command(id, args) {
            return Some(result);
        }
        let preset = match id {
            "transform.move" => None,
            "transform.rotate" => Some(serde_json::json!({ "how": "rotate" })),
            _ => return None,
        };
        Some(self.transform(preset))
    }

    /// Duplicate (⌘D): a copy of what is selected, where it is and
    /// selected, so Move or Rotate takes it next; nothing to drag or type.
    /// Whole bodies copy through Move/Copy Bodies, Copy on and kept at once
    /// (one step of the part's Undo, folded in Freeform); faces through
    /// Offset Surface at 0, a surface body per connected set; in Freeform
    /// the Curves' curves and points with what goes with them, and the
    /// model's edges and vertices as curves and points of the Curves, free
    /// of the model. One kind at a time. Nothing selected: Move/Copy Bodies
    /// waiting with Copy on, as every tool opens.
    fn duplicate(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let what = d.to_duplicate();
        // bodies and the Curves' curves: copied together, the curves carried
        // by the bodies' copy
        let both =
            d.is_free() && what.bodies && what.curves && !what.faces && what.model.is_empty();
        let curves = !both && (what.curves || !what.model.is_empty());
        if [what.bodies, what.faces, curves]
            .iter()
            .filter(|k| **k)
            .count()
            > 1
        {
            return Err(words::DUPLICATE_TAKES_BODIES_WITH_CURVES_FACES.into());
        }
        if curves {
            if !d.is_free() {
                return Err(words::EDGES_AND_VERTICES_DUPLICATE_AS_CURVES.into());
            }
            return self.duplicate_curves(what.model);
        }
        if what.faces {
            self.start_surface_at(OpKind::OffsetSurface, Some(0.0))?;
        } else {
            self.start_carrying(|s| s.start_body_op_on(OpKind::MoveBodies, false))?;
            self.feature_option(&serde_json::json!({ "copy": true }))?;
            if !what.bodies {
                return Ok(());
            }
        }
        if let Some(t) = self.active_mut().and_then(|d| d.feature_tool.as_mut()) {
            t.select_made = true;
        }
        self.feature_accept();
        Ok(())
    }

    /// Duplicate in the Curves: the Curves' curves and points selected
    /// (`curves`, with what goes with them, as ⌘C copies them) and the
    /// model's edges and vertices `model`, as the Curves' underlay has them
    /// where they are, in one step; the copies selected once made, nothing
    /// else.
    fn duplicate_curves(
        &mut self,
        model: Vec<pfeature::ElementRef>,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if !d.curves_live() {
            return Err(FINISH_FIRST.into());
        }
        let picked = d.curves_selected();
        let choice = d.transform_choice;
        let plane = d.construction_axes();
        let e = d
            .editor
            .as_mut()
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        let sp = e
            .space
            .as_ref()
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        let mut shapes = vec![];
        // the view names an element by the part's whole shape (`Part`), the
        // underlay by the feature that last changed its body; in Freeform
        // every body is the Base's and the Curves come right after it, so
        // the two count the same bodies in the same order: the same number
        let part = d.state.part.as_ref().map(|p| p.name.clone());
        let sketches: BTreeSet<&ObjectName> = d.sketches.keys().collect();
        for r in &model {
            let shape = sp
                .underlay
                .iter()
                .find(|u| {
                    &u.source == r
                        || (Some(&r.object) == part.as_ref()
                            && u.source.element == r.element
                            && !sketches.contains(&u.source.object))
                })
                .and_then(|u| u.space.clone());
            match shape {
                Some(shape) => shapes.push(shape),
                None if sp.underlay.is_empty() => {
                    return Err(words::THE_MODELS_EDGES_ARE_STILL_BEING.into());
                }
                None => {
                    return Err(words::element_has_no_curve_to_copy(&r.element.as_str()));
                }
            }
        }
        let truth = sp.truth.clone();
        let (mut ops, clip) = if picked.is_empty() {
            (vec![psketch::SketchOp::OnPlane { plane: None }], None)
        } else {
            crate::curves_move::CurvesMove::begin(
                crate::curves_move::How::Move,
                true,
                &truth,
                &picked,
                choice,
                plane,
            )?
            .ops()
        };
        let first = clip.as_ref().map_or(0, |c| c.geometry.len());
        ops.extend(cad_sketch::space::copied_edges_ops(&shapes, first));
        e.snap = None;
        if shapes.is_empty() {
            e.send_batch(words::DUPLICATE_CURVES, ops, clip);
        } else {
            let title = if picked.is_empty() {
                words::DUPLICATE_EDGES
            } else {
                words::DUPLICATE
            };
            e.send_selecting(title, ops);
            // the copies alone selected once made
            d.selection.items.clear();
        }
        self.after_sketch_input();
        Ok(())
    }

    fn transform(&mut self, preset: Option<Value>) -> Result<(), cad_words::Text> {
        let bodies_key = self.key_label("selection.bodies_only");
        if let Some(why) = self
            .active()
            .and_then(|d| d.transform_refusal(bodies_key.as_deref()))
        {
            return Err(why);
        }
        let copies = preset
            .as_ref()
            .and_then(|p| p.get("copy"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if copies && self.active().is_some_and(OpenDocument::faces_to_move) {
            let select = match &bodies_key {
                Some(k) => words::select_the_body_whole_k_selects(&k).to_string(),
                None => words::SELECT_THE_BODY_WHOLE.text().into(),
            };
            return Err(words::duplicate_copies_whole_bodies_select_faces(&select));
        }
        // The Plasticity preset's keys: faces and edges selected move on their body,
        // in either mode; the Curves' curves selected with bodies go with
        // them
        self.start_carrying(|s| s.start_body_op_on(OpKind::MoveBodies, true))?;
        if let Some(args) = preset {
            self.feature_option(&args)?;
        }
        Ok(())
    }
}

/// What Duplicate copies of the selection ([`OpenDocument::to_duplicate`]).
#[derive(Debug, Default, PartialEq)]
pub struct ToDuplicate {
    /// Bodies selected whole.
    pub bodies: bool,
    /// Faces of a body that are not all of it.
    pub faces: bool,
    /// The model's edges and vertices, copied into the Curves.
    pub model: Vec<pfeature::ElementRef>,
    /// The Curves' own curves and points.
    pub curves: bool,
}

impl OpenDocument {
    /// Why Move, Rotate or Duplicate cannot take what is selected now, in
    /// words for the status bar: a body's point (`bodies_key` the key
    /// selecting bodies only). `None` where it can: whole bodies, faces and
    /// edges (moved on their body), or nothing (the Curves' go to their own).
    pub fn transform_refusal(&self, bodies_key: Option<&str>) -> Option<cad_words::Text> {
        let point = self.selection.items.iter().any(|i| {
            i.element
                .as_ref()
                .is_some_and(|e| e.as_str().starts_with("Vertex"))
        });
        point.then(|| {
            let select = match bodies_key {
                Some(k) => words::its_faces_or_edges_or_the(&k),
                None => words::ITS_FACES_OR_EDGES_OR_THE_2.into(),
            };
            words::moving_a_bodys_point_is_not(select)
        })
    }

    /// What Duplicate copies of the selection: bodies
    /// selected whole, faces of a body that are not all of it (with Bodies
    /// alone a face clicked stands for its body), the model's edges and
    /// vertices, and whether the Curves' own are among it.
    pub fn to_duplicate(&self) -> ToDuplicate {
        let curves = self.free_curves();
        let whole = self.body_rows_selected();
        let f = self.model_filter();
        let bodies_only = f.bodies && !f.faces;
        let mut out = ToDuplicate {
            bodies: !whole.is_empty(),
            ..ToDuplicate::default()
        };
        for i in &self.selection.items {
            if Some(&i.object) == curves {
                out.curves = true;
                continue;
            }
            let Some(e) = i.element.as_ref() else {
                continue;
            };
            let name = e.as_str();
            if name.starts_with("Edge") || name.starts_with("Vertex") {
                out.model.push(pfeature::ElementRef {
                    object: i.object.clone(),
                    element: e.clone(),
                });
            } else if name.starts_with("Face") {
                match self.body_of_face(&i.object, e) {
                    _ if bodies_only => out.bodies = true,
                    Some(b) if whole.contains(b) => {}
                    _ => out.faces = true,
                }
            }
        }
        out
    }

    /// Whether Move/Copy and Scale start on faces and edges moved on their
    /// body, the faces round them following (face modelling): a face or an edge selected that is not its body
    /// whole, and faces select (with Bodies alone a face clicked stands for
    /// its body).
    pub fn faces_to_move(&self) -> bool {
        let f = self.model_filter();
        if f.bodies && !f.faces {
            return false;
        }
        let whole = self.body_rows_selected();
        self.selection.items.iter().any(|i| {
            i.element.as_ref().is_some_and(|e| {
                e.as_str().starts_with("Edge")
                    || (e.as_str().starts_with("Face")
                        && self
                            .body_of_face(&i.object, e)
                            .is_none_or(|b| !whole.contains(b)))
            })
        })
    }
}

impl AppState {
    /// The last tool started in the part showing, started again on the selection as its
    /// own key starts it. Nothing started yet: says so.
    fn repeat_tool(&mut self) -> Result<(), cad_words::Text> {
        let id = self
            .active()
            .and_then(|d| d.last_tool.clone())
            .ok_or(cad_words::Text::from(words::NO_TOOL_HAS_RUN_IN_THIS))?;
        let spec = self
            .commands
            .get(&id)
            .map(|s| s.id)
            .ok_or(cad_words::Text::from(words::THAT_TOOL_IS_NOT_THERE_ANY))?;
        cad_commands::CommandHandler::execute(self, spec, Value::Null)
    }

    /// After command `id` ran: a tool it started in part `idle` (none ran
    /// there before it) is that part's last tool, unless it was Edit, a
    /// sketch or the last tool again.
    pub(super) fn note_last_tool(&mut self, id: &str, idle: Option<DocId>) {
        if !starts_something(id)
            || matches!(
                id,
                "feature.edit"
                    | "feature.edit_copier"
                    | "tool.repeat"
                    | "sketch.edit"
                    | "body.edit"
            )
        {
            return;
        }
        if let Some(d) = self
            .active_mut()
            .filter(|d| Some(d.id) == idle && d.feature_tool.is_some())
        {
            d.last_tool = Some(id.to_owned());
        }
    }
}

impl AppState {
    /// Orientation and Pivot while Move, Rotate, Scale or Duplicate runs: W the next orientation (`to`, one by its word),
    /// the next pivot (`to`, one), V placing the pivot where the next click
    /// lands, Alt+V taking it away. `None` for any other command.
    fn transform_frame_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        use crate::transform_frame::{Orientation, Pivot};
        if let Some(done) = self.bodies_frame_command(id, args) {
            return Some(done);
        }
        let to = args.get("to").and_then(Value::as_str);
        let d = self.active_mut()?;
        let plane = d.construction_axes();
        let m = d.curves_move.as_mut()?;
        let mut c = m.choice;
        let said = match id {
            "transform.orientation" => {
                c.orientation = to
                    .and_then(Orientation::parse)
                    .unwrap_or(c.orientation.next());
                words::orientation_label(c.orientation.label_msg())
            }
            "transform.pivot" => {
                c.pivot = to.and_then(Pivot::parse).unwrap_or(c.pivot.next());
                // a pivot chosen stands in for one placed
                c.placed = None;
                words::pivot_label(c.pivot.label_msg())
            }
            "transform.place_pivot" => {
                m.placing = true;
                m.entry = None;
                self.say(words::CLICK_WHERE_THE_PIVOT_GOES_A, false);
                return Some(Ok(()));
            }
            "transform.clear_pivot" => {
                if c.placed.is_none() && !m.placing {
                    return Some(Err(words::NO_PIVOT_IS_PLACED.into()));
                }
                c.placed = None;
                words::pivot_label(c.pivot.label_msg())
            }
            _ => return None,
        };
        m.plane = plane;
        m.set_choice(c);
        d.transform_choice = crate::transform_frame::Choice { placed: None, ..c };
        self.curves_move_shown();
        self.say(said.clone(), false);
        Some(Ok(()))
    }

    /// Orientation and Pivot while Move/Copy Bodies or Scale runs, through its contract's options and boxes: W the
    /// other orientation; the next pivot (`to`, one); V clicks into the box
    /// of the point it turns or scales about; Alt+V empties it. `None`
    /// with neither running.
    fn bodies_frame_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        use crate::feature_bodyops::ScaleAbout;
        use crate::feature_move::BodyPivot;
        use crate::tool_words::BodyMove;
        if !id.starts_with("transform.") {
            return None;
        }
        let t = self.active().and_then(|d| d.feature_tool.as_ref())?;
        let b = t.op.as_ref().and_then(Op::bodies)?;
        let to = args.get("to").and_then(Value::as_str);
        let scale = match b.kind {
            OpKind::Scale => true,
            OpKind::MoveBodies => false,
            _ => return None,
        };
        let m = &b.moving;
        let s = &b.scaling;
        let turns = !scale && m.how == BodyMove::Rotate && m.about.is_some();
        Some(match id {
            "transform.orientation" => {
                let applies = if scale {
                    !s.uniform
                } else {
                    matches!(m.how, BodyMove::Translate | BodyMove::Rotate)
                };
                if !applies {
                    return Some(Err(if scale {
                        words::A_UNIFORM_SCALE_GOES_THE_SAME.into()
                    } else {
                        words::ONLY_TRANSLATE_AND_ROTATE_GO_ALONG.into()
                    }));
                }
                let plane = if scale { s.on_plane } else { m.on_plane };
                // faces moved on their body: Normal, square to the face
                // picked last, between World and Plane
                let face = b
                    .on_faces
                    .then(|| {
                        b.faces
                            .iter()
                            .rev()
                            .find(|r| r.element.as_str().starts_with("Face"))
                            .cloned()
                    })
                    .flatten();
                let frame = if scale {
                    s.frame.clone()
                } else {
                    m.frame.clone()
                };
                let normal = plane && face.is_some() && frame == face;
                let word = to.unwrap_or(match (plane, normal) {
                    (false, _) if face.is_some() => "normal",
                    (false, _) | (true, true) => "plane",
                    (true, false) => "world",
                });
                match (word, face) {
                    ("normal", Some(face)) => self.orient_normal(face),
                    ("normal", None) => Err(words::NORMAL_GOES_SQUARE_TO_A_FACE.into()),
                    ("plane", _) if normal => self.tool_box_emptied("frame"),
                    _ => self.feature_option(&serde_json::json!({ "orientation": word })),
                }
            }
            "transform.pivot" if scale => {
                // a line is Freestyle's to set
                let all = &ScaleAbout::ALL[..ScaleAbout::ALL.len() - 1];
                let i = all.iter().position(|a| *a == s.about).unwrap_or(0);
                let next = all[(i + 1) % all.len()];
                let word = to.unwrap_or(next.word());
                self.feature_option(&serde_json::json!({ "scale_about": word }))
            }
            "transform.pivot" if turns => {
                let i = BodyPivot::ALL
                    .iter()
                    .position(|p| *p == m.pivot)
                    .unwrap_or(0);
                let word = to.unwrap_or(BodyPivot::ALL[(i + 1) % BodyPivot::ALL.len()].word());
                self.feature_option(&serde_json::json!({ "pivot": word }))
            }
            "transform.place_pivot" if scale => self
                .feature_option(&serde_json::json!({ "scale_about": "point" }))
                .and_then(|()| self.tool_box_active("point")),
            "transform.place_pivot" if turns => self.tool_box_active("centre"),
            "transform.clear_pivot" if scale => {
                if s.about != ScaleAbout::Point {
                    return Some(Err(words::NO_POINT_IS_PICKED_TO_SCALE.into()));
                }
                self.feature_option(&serde_json::json!({ "scale_about": "bbox" }))
            }
            "transform.clear_pivot" if turns => {
                if m.centre.is_none() {
                    return Some(Err(words::NO_POINT_IS_PICKED_TO_TURN.into()));
                }
                self.tool_box_emptied("centre")
            }
            _ => Err(words::ONLY_ROTATE_TURNS_ABOUT_A_PIVOT.into()),
        })
    }

    /// Scale's X, Y and Z apart, for a drive along some of them: the Curves' (`curves`; an arc refuses), else
    /// Scale's Uniform off, Y and Z starting as X.
    pub(crate) fn scale_apart(&mut self, curves: bool) -> Result<(), cad_words::Text> {
        if curves {
            let m = self
                .active_mut()
                .and_then(|d| d.curves_move.as_mut())
                .ok_or(cad_words::Text::from(words::START_SCALE_FIRST))?;
            if m.arcs {
                return Err(words::AN_ARC_OR_A_CIRCLE_SCALES.into());
            }
            if m.uniform {
                m.set_uniform(false);
            }
            return Ok(());
        }
        let uniform = self
            .active()
            .and_then(|d| d.feature_tool.as_ref())
            .and_then(|t| t.op.as_ref())
            .and_then(Op::bodies)
            .is_some_and(|b| b.scaling.uniform);
        if uniform {
            self.feature_option(&serde_json::json!({ "uniform": false }))?;
        }
        Ok(())
    }

    /// Clicks go into the running tool's box `input` now.
    fn tool_box_active(&mut self, input: &str) -> Result<(), cad_words::Text> {
        let t = self
            .active_mut()
            .and_then(|d| d.feature_tool.as_mut())
            .ok_or(cad_words::Text::from(words::START_A_FEATURE_TOOL_FIRST))?;
        let o = crate::tool_bind::options_of(t);
        let on = t
            .contract
            .as_mut()
            .ok_or(cad_words::Text::from(words::THAT_TOOL_HAS_NO_BOXES))?;
        on.activate(&o, input);
        let prompt = on.input(&o, input).map(|i| i.prompt);
        if let Some(p) = prompt.filter(|p| !p.is_empty()) {
            self.say(p, false);
        }
        Ok(())
    }

    /// Orientation Normal on faces moved on their body:
    /// Plane, the face picked last its plane.
    fn orient_normal(&mut self, face: pfeature::ElementRef) -> Result<(), cad_words::Text> {
        self.feature_option(&serde_json::json!({ "orientation": "plane" }))?;
        let t = self
            .active_mut()
            .and_then(|d| d.feature_tool.as_mut())
            .ok_or(cad_words::Text::from(words::START_A_FEATURE_TOOL_FIRST))?;
        let o = crate::tool_bind::options_of(t);
        let on = t
            .contract
            .as_mut()
            .ok_or(cad_words::Text::from(words::THAT_TOOL_HAS_NO_BOXES))?;
        while on.remove("frame", 0) {}
        on.toggle(
            &o,
            "frame",
            cad_tools::Pick::new(
                cad_tools::Element::Face(cad_tools::FaceFacts::UNKNOWN),
                face.object,
                face.element.as_str(),
            ),
        );
        crate::tool_bind::sync(t);
        t.rebuild();
        self.flush_feature();
        self.say(words::ORIENTATION_NORMAL, false);
        Ok(())
    }

    /// The running tool's box `input` emptied, and the tool as it leaves it.
    fn tool_box_emptied(&mut self, input: &str) -> Result<(), cad_words::Text> {
        let t = self
            .active_mut()
            .and_then(|d| d.feature_tool.as_mut())
            .ok_or(cad_words::Text::from(words::START_A_FEATURE_TOOL_FIRST))?;
        let on = t
            .contract
            .as_mut()
            .ok_or(cad_words::Text::from(words::THAT_TOOL_HAS_NO_BOXES))?;
        while on.remove(input, 0) {}
        crate::tool_bind::sync(t);
        t.error = None;
        t.rebuild();
        self.flush_feature();
        Ok(())
    }

    /// Orientation Plane chosen on Move/Copy Bodies or Scale with no plane
    /// in its box: the plane clicked in the tree (the Curves', in Freeform)
    /// goes in, as Normal To and the Curves' drawing use it.
    pub(super) fn fill_frame_plane(&mut self) {
        let Some(d) = self.active_mut() else { return };
        let picked = d
            .editor
            .as_ref()
            .and_then(|e| e.space.as_ref())
            .and_then(|sp| sp.plane_picked.clone());
        let Some(t) = d.feature_tool.as_mut() else {
            return;
        };
        let wants = match t.op.as_ref().and_then(Op::bodies) {
            Some(b) if b.kind == OpKind::Scale => b.scaling.on_plane && b.scaling.frame.is_none(),
            Some(b) if b.kind == OpKind::MoveBodies => {
                b.moving.on_plane && b.moving.frame.is_none()
            }
            _ => false,
        };
        let (true, Some(plane)) = (wants, picked) else {
            return;
        };
        let o = crate::tool_bind::options_of(t);
        let Some(on) = t.contract.as_mut() else {
            return;
        };
        on.toggle(
            &o,
            "frame",
            cad_tools::Pick::whole(cad_tools::Element::Plane, plane),
        );
        crate::tool_bind::sync(t);
        t.rebuild();
        self.flush_feature();
    }

    /// Whether V was pressed and the next click places the pivot.
    pub fn curves_pivot_placing(&self) -> bool {
        self.active()
            .and_then(|d| d.curves_move.as_ref())
            .is_some_and(|m| m.placing)
    }

    /// Where the pivot would land at pixel `(x, y)`: as every click on what
    /// the view draws lands (`view_land`, Freestyle's too), level with the
    /// pivot as it stands where nothing is under the pointer; ⌘ held snaps
    /// to nothing.
    fn pivot_landing(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        mods: Mods,
    ) -> Option<crate::app_state::freestyle_app::Landed> {
        let anchor = self.active()?.curves_move.as_ref()?.gizmo().centre;
        self.view_land(x, y, w, h, !mods.cmd, false, anchor)
    }

    /// The pointer at pixel `(x, y)` while the pivot is placed: where it
    /// would land is marked, ringed where it snaps.
    pub(crate) fn curves_pivot_hover(&mut self, x: f64, y: f64, w: f64, h: f64, mods: Mods) {
        self.relens();
        let landing = self
            .pivot_landing(x, y, w, h, mods)
            .map(|l| (l.at, l.snapped));
        if let Some(m) = self.active_mut().and_then(|d| d.curves_move.as_mut()) {
            m.landing = landing;
        }
    }

    /// A press in the view while the Curves' Move, Rotate, Scale or
    /// Duplicate runs: after V, the pivot goes where it lands, facing as the
    /// face it landed on does (Orientation's Pivot); else it does nothing.
    /// Whether it placed one.
    pub(crate) fn curves_pivot_click(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        mods: Mods,
    ) -> bool {
        if !self.curves_pivot_placing() {
            return false;
        }
        self.relens();
        let Some(landed) = self.pivot_landing(x, y, w, h, mods) else {
            return false;
        };
        let Some(d) = self.active_mut() else {
            return false;
        };
        let normal = landed
            .on_face
            .then(|| d.face_under(x, y, w, h))
            .flatten()
            .map(|f| DVec3::from_array(f.normal));
        let plane = d.construction_axes();
        let Some(m) = d.curves_move.as_mut() else {
            return false;
        };
        m.plane = plane;
        m.place_pivot(landed.at, normal);
        self.curves_move_shown();
        self.say(words::PIVOT_PLACED_ALT_V_TAKES_IT, false);
        true
    }

    /// Move, Rotate, Scale and Duplicate on the Curves' curves and points
    /// selected in Freeform, and its OK, Cancel and
    /// values; `None` for any other command, or with none of the Curves'
    /// selected (bodies then go to Move/Copy Bodies or Scale).
    fn curves_move_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        use crate::curves_move::{Field, How};
        match id {
            "curves.transform_accept" => return Some(self.curves_move_accept()),
            "curves.transform_cancel" => return Some(self.curves_move_cancel()),
            "curves.transform_type" => {
                let units = self.units();
                let m = self.active_mut().and_then(|d| d.curves_move.as_mut())?;
                let field = args
                    .get("field")
                    .and_then(Value::as_str)
                    .and_then(Field::parse)
                    .filter(|f| m.fields().contains(f))
                    .unwrap_or(m.field);
                // typed in already: a click places the caret
                if m.entry.is_none() || field != m.field {
                    m.field = field;
                    m.entry = Some(crate::value_field::ValueField::open(
                        m.value_of(field),
                        None,
                        m.field_kind(field),
                        units,
                        &cad_core::units::NoScope,
                    ));
                }
                return Some(Ok(()));
            }
            "curves.transform_axis" => {
                let m = self.active_mut().and_then(|d| d.curves_move.as_mut())?;
                let axis = args.get("axis").and_then(Value::as_u64).unwrap_or(2) as usize;
                m.set_axis(axis);
                self.curves_move_shown();
                return Some(Ok(()));
            }
            "curves.transform_uniform" => {
                let m = self.active_mut().and_then(|d| d.curves_move.as_mut())?;
                let on = args
                    .get("on")
                    .and_then(Value::as_bool)
                    .unwrap_or(!m.uniform);
                if !on && m.arcs {
                    return Some(Err(words::AN_ARC_OR_A_CIRCLE_SCALES_2.into()));
                }
                m.set_uniform(on);
                self.curves_move_shown();
                return Some(Ok(()));
            }
            _ => {}
        }
        let (how, copy) = match id {
            "transform.move" => (How::Move, false),
            "transform.rotate" => (How::Rotate, false),
            "feature.scale" => (How::Scale, false),
            _ => return None,
        };
        let d = self.active()?;
        if !d.is_free() || d.curves_selected().is_empty() {
            return None;
        }
        // bodies selected with them: Move/Copy Bodies carries the curves
        // (`app_carry`); Scale takes one kind at a time
        if !d.body_rows_selected().is_empty() {
            return match how {
                How::Scale => Some(Err(words::SCALE_TAKES_BODIES_OR_CURVES_ONE.into())),
                _ => None,
            };
        }
        Some(self.curves_move_begin(how, copy))
    }

    /// The session begun on the Curves' editor's selection, its gizmo at
    /// the pivot along the orientation's axes, as the last one left them;
    /// the Curves as they leave them shown as its values change.
    fn curves_move_begin(
        &mut self,
        how: crate::curves_move::How,
        copy: bool,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if !d.curves_live() {
            return Err(FINISH_FIRST.into());
        }
        let picked = d.curves_selected();
        let choice = d.transform_choice;
        let plane = d.construction_axes();
        let e = d
            .editor
            .as_mut()
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        e.selection = picked;
        let truth = e
            .space
            .as_ref()
            .map(|sp| sp.truth.clone())
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        let m =
            crate::curves_move::CurvesMove::begin(how, copy, &truth, &e.selection, choice, plane)?;
        let hint = match how {
            crate::curves_move::How::Move => words::DRAG_AN_ARROW_A_SQUARE_OR,
            crate::curves_move::How::Rotate => words::DRAG_A_RING_OR_TYPE_AN,
            crate::curves_move::How::Scale => words::DRAG_THE_CIRCLE_OR_TYPE_A,
        };
        d.curves_move = Some(m);
        d.gizmo = Default::default();
        self.say(hint, false);
        Ok(())
    }

    /// Whether the Curves' Move, Rotate, Scale or Duplicate runs.
    pub fn curves_moving(&self) -> bool {
        self.active().is_some_and(|d| d.curves_move.is_some())
    }

    /// The Curves' editor shows them as the session leaves them now.
    pub(crate) fn curves_move_shown(&mut self) {
        let Some(d) = self.active_mut() else { return };
        let Some(preview) = d.curves_move.as_ref().and_then(|m| m.preview()) else {
            return;
        };
        if let Some(e) = d.editor.as_mut() {
            let kept = e.selection.clone();
            e.set_state(preview);
            e.selection = kept;
        }
    }

    /// The value typed, read and made so; the field kept open with its
    /// error where it cannot be.
    fn curves_move_read(&mut self) -> Result<(), cad_words::Text> {
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let Some(m) = self.active_mut().and_then(|d| d.curves_move.as_mut()) else {
            return Ok(());
        };
        let Some(mut f) = m.entry.take() else {
            return Ok(());
        };
        let field = m.field;
        let typed = f
            .read(&cad_core::units::Vars(&vars))
            .and_then(|t| m.typed(field, t.value()));
        if let Err(e) = typed {
            f.error = Some(e);
            m.entry = Some(f);
            return Err(words::FIX_THE_VALUE_FIRST.into());
        }
        Ok(())
    }

    /// OK: a value typed goes in first, then the change goes to the engine
    /// as one step of the part's Undo. As it was: it ends, nothing sent.
    fn curves_move_accept(&mut self) -> Result<(), cad_words::Text> {
        self.curves_move_read()?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some(m) = d.curves_move.take() else {
            return Ok(());
        };
        let e = d
            .editor
            .as_mut()
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        e.snap = None;
        if m.still() {
            e.set_state(m.before.clone());
            return Ok(());
        }
        let (ops, clip) = m.ops();
        if let Some(preview) = m.preview() {
            e.set_state(preview);
        }
        e.selection = m.kept_selection();
        e.send_batch(m.name(), ops, clip);
        self.after_sketch_input();
        Ok(())
    }

    /// Esc: a value typed goes first, then a pivot being placed; then the
    /// Curves as they were, nothing sent.
    fn curves_move_cancel(&mut self) -> Result<(), cad_words::Text> {
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        let Some(m) = d.curves_move.as_mut() else {
            return Ok(());
        };
        if m.entry.take().is_some() {
            return Ok(());
        }
        if std::mem::take(&mut m.placing) {
            m.landing = None;
            return Ok(());
        }
        let m = d.curves_move.take().expect("open: just read");
        if let Some(e) = d.editor.as_mut() {
            let kept = e.selection.clone();
            e.set_state(m.before);
            e.selection = kept;
            e.snap = None;
        }
        d.gizmo = Default::default();
        Ok(())
    }

    /// The keys while it runs: a digit starts the value along the last axis
    /// dragged, the field takes the keys typed, Tab goes to the next value,
    /// Enter is OK and Esc Cancel (the field's first), as Move or Rotate
    /// Component's (`transform_key`). W, V and Alt+V are the keymap's.
    pub(crate) fn curves_move_key(&mut self, key: &str, ch: Option<char>) -> bool {
        // a value typed while a key drives the gizmo: the drive stops where
        // it is, the value typed along its axis
        if ch.is_some_and(crate::value_field::starts_value)
            && self
                .active()
                .and_then(|d| d.curves_move.as_ref())
                .is_some_and(|m| m.entry.is_none())
        {
            self.gizmo_drive_click();
        }
        let units = self.units();
        let Some(m) = self.active_mut().and_then(|d| d.curves_move.as_mut()) else {
            return false;
        };
        use crate::value_field::Keyed;
        if m.entry.is_none() {
            if let Some(c) = ch
                && crate::value_field::starts_value(c)
            {
                m.placing = false;
                m.field = m.first_field();
                m.entry = Some(crate::value_field::ValueField::starting(
                    c,
                    m.field_kind(m.field),
                    units,
                ));
                return true;
            }
            return match key {
                "enter" => {
                    self.run("curves.transform_accept", Value::Null);
                    true
                }
                "escape" => {
                    self.run("curves.transform_cancel", Value::Null);
                    true
                }
                _ => false,
            };
        }
        match crate::value_field::field_key(&mut m.entry, key, ch) {
            Keyed::Enter => {
                self.run("curves.transform_accept", Value::Null);
                true
            }
            Keyed::Tab => {
                if self.curves_move_read().is_ok() {
                    self.curves_move_shown();
                    if let Some(m) = self.active_mut().and_then(|d| d.curves_move.as_mut()) {
                        let next = m.next_field(m.field);
                        m.field = next;
                        m.entry = Some(crate::value_field::ValueField::open(
                            m.value_of(next),
                            None,
                            m.field_kind(next),
                            units,
                            &cad_core::units::NoScope,
                        ));
                    }
                }
                true
            }
            Keyed::Taken => true,
            Keyed::Not => false,
        }
    }

    /// A click anywhere confirms the value typed (as Tab would): the curves
    /// go there, the session still open.
    pub(crate) fn commit_curves_move_typing(&mut self) -> bool {
        let open = self
            .active()
            .and_then(|d| d.curves_move.as_ref())
            .is_some_and(|m| m.entry.is_some());
        if !open {
            return false;
        }
        if self.curves_move_read().is_ok() {
            self.curves_move_shown();
        }
        true
    }
}

impl OpenDocument {
    /// The construction plane's X, Y and normal: the plane clicked in the
    /// tree, which Normal To and the Curves' drawing go to; `None`, the Top
    /// Plane's, the part's own.
    pub(crate) fn construction_axes(&self) -> Option<[DVec3; 3]> {
        let name = self
            .editor
            .as_ref()?
            .space
            .as_ref()?
            .plane_picked
            .as_ref()?;
        let [_, x, y, n] = self.plane_frame(name)?;
        Some([x, y, n])
    }
}

// ------------------------------------------------------ Fit Curve

impl AppState {
    /// Fit Curve on the Curves and its card's commands (`crate::curves_fit`);
    /// `None` for any other command.
    pub(super) fn curves_fit_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "curves.fit" => Some(self.curves_fit_begin()),
            "curves.fit_accept" => Some(self.curves_fit_accept()),
            "curves.fit_cancel" => Some(self.curves_fit_cancel()),
            "curves.fit_degree" => {
                let degree = args
                    .get("degree")
                    .and_then(Value::as_u64)
                    .and_then(|d| usize::try_from(d).ok())
                    .filter(|d| crate::curves_fit::DEGREES.contains(d));
                let Some(degree) = degree else {
                    return Some(Err(words::CURVES_FIT_DEGREE_TAKES_A_DEGREE.into()));
                };
                let f = self.active_mut().and_then(|d| d.curves_fit.as_mut())?;
                f.set_degree(degree);
                self.curves_fit_shown();
                Some(Ok(()))
            }
            // a click on the tolerance: typed in, on what it holds
            "curves.fit_type" => {
                let units = self.units();
                let f = self.active_mut().and_then(|d| d.curves_fit.as_mut())?;
                if f.entry.is_none() {
                    f.entry = Some(crate::value_field::ValueField::open(
                        f.tolerance,
                        None,
                        cad_core::expr::Kind::Length,
                        units,
                        &cad_core::units::NoScope,
                    ));
                }
                Some(Ok(()))
            }
            _ => None,
        }
    }

    /// Whether Fit Curve runs on the Curves.
    pub fn curves_fitting(&self) -> bool {
        self.active().is_some_and(|d| d.curves_fit.is_some())
    }

    /// Begun on the Curves' curves selected: the fit shown in their place.
    fn curves_fit_begin(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if !d.is_free() {
            return Err(words::FIT_CURVE_WORKS_ON_THE_CURVES.into());
        }
        if !d.curves_live() {
            return Err(FINISH_FIRST.into());
        }
        let picked = d.curves_selected();
        let e = d
            .editor
            .as_mut()
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        let truth = e
            .space
            .as_ref()
            .map(|sp| sp.truth.clone())
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        let f = crate::curves_fit::CurvesFit::begin(
            &truth,
            &picked,
            crate::curves_fit::TOLERANCE,
            crate::curves_fit::DEGREES[0],
        )?;
        e.snap = None;
        d.curves_fit = Some(f);
        d.gizmo = Default::default();
        self.curves_fit_shown();
        self.say(words::TYPE_A_TOLERANCE_OR_PICK_A, false);
        Ok(())
    }

    /// The Curves' editor shows them with the fit in the run's place, the fit
    /// selected; as they were where the values make none.
    pub(crate) fn curves_fit_shown(&mut self) {
        let Some(d) = self.active_mut() else { return };
        let Some(f) = d.curves_fit.as_ref() else {
            return;
        };
        let shown = f.preview();
        let before = f.before.clone();
        let Some(e) = d.editor.as_mut() else { return };
        match shown {
            Some(state) => {
                let last = state.geometry.last().map(|g| g.id);
                e.set_state(state);
                e.selection = last
                    .map(|geo| SketchItem::Edge { geo })
                    .into_iter()
                    .collect();
            }
            None => e.set_state(before),
        }
    }

    /// The tolerance typed, read and made so; the field kept open with its
    /// error where it cannot be.
    fn curves_fit_read(&mut self) -> Result<(), cad_words::Text> {
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let Some(f) = self.active_mut().and_then(|d| d.curves_fit.as_mut()) else {
            return Ok(());
        };
        let Some(mut field) = f.entry.take() else {
            return Ok(());
        };
        let typed = field
            .read(&cad_core::units::Vars(&vars))
            .and_then(|t| f.set_tolerance(t.value()));
        if let Err(e) = typed {
            field.error = Some(e);
            f.entry = Some(field);
            return Err(words::FIX_THE_VALUE_FIRST.into());
        }
        Ok(())
    }

    /// OK: a tolerance typed goes in first, then the fit goes to the engine as
    /// one step of the part's Undo, selected once made.
    fn curves_fit_accept(&mut self) -> Result<(), cad_words::Text> {
        self.curves_fit_read()?;
        self.curves_fit_shown();
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some(f) = d.curves_fit.take() else {
            return Ok(());
        };
        let ops = f.ops();
        let e = d
            .editor
            .as_mut()
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        if ops.is_empty() {
            e.set_state(f.before.clone());
            return Err(words::THOSE_CURVES_MAKE_NO_CURVE_TO.into());
        }
        e.send_selecting(f.name(), ops);
        // the curve alone selected once made
        d.selection.items.clear();
        self.after_sketch_input();
        Ok(())
    }

    /// Esc: a tolerance being typed goes first; then the Curves as they were,
    /// the run selected again, nothing sent.
    fn curves_fit_cancel(&mut self) -> Result<(), cad_words::Text> {
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        let Some(f) = d.curves_fit.as_mut() else {
            return Ok(());
        };
        if f.entry.take().is_some() {
            return Ok(());
        }
        let f = d.curves_fit.take().expect("open: just read");
        if let Some(e) = d.editor.as_mut() {
            e.set_state(f.before);
            e.selection = f
                .run
                .iter()
                .map(|(geo, _)| SketchItem::Edge { geo: *geo })
                .collect();
        }
        Ok(())
    }

    /// The keys while it runs: a digit starts the tolerance, the field takes
    /// what is typed, Enter is OK and Esc Cancel (the field's first). Every
    /// other plain key is its own (nothing of the Curves acts on the fit
    /// shown); a chord goes to the keymap (`cmd`).
    pub(crate) fn curves_fit_key(&mut self, key: &str, ch: Option<char>, cmd: bool) -> bool {
        let units = self.units();
        let Some(f) = self.active_mut().and_then(|d| d.curves_fit.as_mut()) else {
            return false;
        };
        use crate::value_field::Keyed;
        if f.entry.is_none() {
            if let Some(c) = ch.filter(|_| !cmd)
                && crate::value_field::starts_value(c)
            {
                f.entry = Some(crate::value_field::ValueField::starting(
                    c,
                    cad_core::expr::Kind::Length,
                    units,
                ));
                return true;
            }
            return match key {
                "enter" => {
                    self.run("curves.fit_accept", Value::Null);
                    true
                }
                "escape" => {
                    self.run("curves.fit_cancel", Value::Null);
                    true
                }
                _ => !cmd,
            };
        }
        match crate::value_field::field_key(&mut f.entry, key, ch) {
            Keyed::Enter => {
                self.run("curves.fit_accept", Value::Null);
                true
            }
            Keyed::Tab => {
                if self.curves_fit_read().is_ok() {
                    self.curves_fit_shown();
                }
                true
            }
            Keyed::Taken => true,
            Keyed::Not => !cmd,
        }
    }

    /// A click anywhere confirms the tolerance typed (as Tab would): the fit
    /// made again, the session still open.
    pub(crate) fn commit_curves_fit_typing(&mut self) -> bool {
        let open = self
            .active()
            .and_then(|d| d.curves_fit.as_ref())
            .is_some_and(|f| f.entry.is_some());
        if !open {
            return false;
        }
        if self.curves_fit_read().is_ok() {
            self.curves_fit_shown();
        }
        true
    }
}
