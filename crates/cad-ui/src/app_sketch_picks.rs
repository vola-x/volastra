//! What an open sketch picks of the model: its faces, its bodies whole and its groups, to project
//! (Project Geometry), to cross with the sketch's plane (Intersection Curve)
//! or only to look at, where the selection filter takes them
//! (`app_select_filter`). They are the part's selection, picked by the same
//! command as in the model (`selection.set`), a face standing for its body or
//! its group as it does there and a gesture taking what it takes there; the
//! sketch's own curves and points, and the model's edges and vertices seen in
//! it, stay the editor's (`Editor::selection`), and come first where both are
//! under the pointer. A 3D sketch picks faces into its own selection, to hold
//! curves to (`space_pick_face`).
//! A child module of `app_state`.

use super::*;
use crate::sketch_edit::EditMode;
use cad_tools::{Kind, gesture};

impl OpenDocument {
    /// The faces a click in the open sketch takes, as themselves or for their
    /// bodies or groups: while selecting with no tool, or while Project
    /// Geometry or Intersection Curve waits, as the selection filter in effect
    /// lets them through; none while a tool, a relation or a dimension takes
    /// the clicks.
    pub(super) fn sketch_model_takes(&self) -> crate::picks::Picks {
        use crate::picks::Picks;
        let Some(e) = self.editor.as_ref() else {
            return Picks::NONE;
        };
        let f = self.filter_in_effect();
        match e.mode {
            // a 3D sketch's faces are its own picks
            EditMode::Select if e.tool.is_none() && !(e.space.is_some() && f.faces) => {
                Picks::FACES.filtered(f)
            }
            EditMode::Project | EditMode::Intersect { .. } => Picks::FACES.filtered(f),
            _ => Picks::NONE,
        }
    }

    /// Whether clicks in the open sketch select: no tool, relation or
    /// dimension taking them, nor Project Geometry or Intersection Curve.
    fn sketch_selecting(&self) -> bool {
        matches!(self.mode, Mode::Sketch(_))
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.tool.is_none() && matches!(e.mode, EditMode::Select))
    }

    /// Whether a click in the open sketch selects faces, bodies or groups of
    /// the model now.
    pub(super) fn sketch_picks_model(&self) -> bool {
        self.sketch_selecting() && self.view_takes().looks_for(Kind::Face)
    }

    /// The part's selection as Project Geometry and Intersection Curve take
    /// it: a body all of whose faces are picked by its name (its element
    /// empty), every body of the part by the part's, so a part of thousands of
    /// faces is one pick and not one a face; a sketch picked whole each of its
    /// curves; anything else as it is, each once. What is there only to light
    /// the sketch's own pick where the view draws it (`keep_lit`) is no pick
    /// of its own: taken too, one click projected two edges, each its own
    /// copy, the sketch's outline drawn twice over.
    pub(super) fn picks_for_sketch(&self) -> Vec<(ObjectName, ElementName)> {
        let whole = ElementName(String::new());
        let bodies = self.body_rows_selected();
        let mut out: Vec<(ObjectName, ElementName)> = match &self.state.part {
            Some(part) if bodies.len() > 1 && bodies.len() == part.bodies.len() => {
                vec![(part.name.clone(), whole.clone())]
            }
            _ => (bodies.iter())
                .map(|b| ((*b).clone(), whole.clone()))
                .collect(),
        };
        for i in &self.selection.items {
            if self.editor.as_ref().is_some_and(|e| lit_for(e, i)) {
                continue;
            }
            match &i.element {
                Some(e) => {
                    let body = self.body_of_face(&i.object, e);
                    if !body.is_some_and(|b| bodies.contains(b)) {
                        out.push((i.object.clone(), e.clone()));
                    }
                }
                // another part's sketch as the part's own
                None if self.is_sketch(&i.object) || interface::is_offered(&i.object) => {
                    out.extend(self.whole_sketch_picks(&i.object))
                }
                None => {
                    let body = (self.bodies().iter())
                        .find(|b| b.name == i.object || b.id == i.object)
                        .filter(|b| !bodies.contains(&b.name));
                    if let Some(b) = body {
                        out.push((b.name.clone(), whole.clone()));
                    }
                }
            }
        }
        let mut seen: HashSet<(ObjectName, ElementName)> = HashSet::new();
        out.retain(|p| seen.insert(p.clone()));
        out
    }

    /// The part's selection without what the open sketch picked of the model
    /// ([`Self::sketch_model_takes`]): a click with no Shift on something else,
    /// or on nothing.
    fn drop_model_picks(&mut self) {
        if let Some(e) = &self.editor {
            self.selection.items.retain(|i| lit_for(e, i));
        }
    }

    /// The sketch's own selection dropped, and what lights it in the view: a
    /// click with no Shift on the model.
    pub(super) fn drop_sketch_picks(&mut self) {
        if let Some(e) = self.editor.as_mut() {
            e.selection.clear();
            sync_lit(e, &mut self.selection.items);
        }
    }
}

impl AppState {
    /// The model's face under a pixel, where a click in the open sketch takes
    /// one.
    fn sketch_face_at(&self, x: f64, y: f64, w: f64, h: f64) -> Option<(ObjectName, ElementName)> {
        let takes = self.active()?.view_takes().looks_for(Kind::Face);
        takes.then(|| self.face_pick(x, y, w, h)).flatten()
    }

    /// What a click takes of the model under a pixel for Project Geometry or
    /// Intersection Curve: the face, or its body whole where the filter takes
    /// bodies and no faces.
    pub(super) fn waiting_face(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    ) -> Option<(ObjectName, ElementName)> {
        let (object, element) = self.sketch_face_at(x, y, w, h)?;
        let body = self.active()?.face_stands_for_body(&object, &element);
        Some(match body {
            Some(body) => (body, ElementName(String::new())),
            None => (object, element),
        })
    }

    /// The pointer over the model in the open sketch: `seen`, the edge or
    /// vertex (or another sketch's curve) the sketch would take there, lit
    /// where the view draws it; else, with `waits` (Project Geometry off every
    /// edge, Intersection Curve) or while selecting over nothing of the
    /// sketch, the face under it, its body or its group whole where it stands
    /// for them, and with ⌘ or Alt held all a click with them takes.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sketch_hover_model(
        &mut self,
        (x, y): (f64, f64),
        (w, h): (f64, f64),
        mods: Mods,
        seen: Option<(ObjectName, ElementName)>,
        waits: bool,
        free: bool,
    ) {
        let picks = free && self.active().is_some_and(OpenDocument::sketch_picks_model);
        let face = (waits || picks)
            .then(|| self.sketch_face_at(x, y, w, h))
            .flatten();
        let on_face = picks && face.is_some();
        let pick = face.or(seen);
        self.set_hover_pick(pick.map(|(o, e)| ModelPick::Element(o, e)));
        let keys = match on_face {
            true => mods.keys(),
            false => gesture::Keys::default(),
        };
        self.gesture_hover_at(keys, x, y, w, h);
    }

    /// A click in the open sketch with no tool and nothing of the sketch
    /// there, on a face the selection filter takes: it joins the part's
    /// selection as the same click in the model puts it there, the sketch's
    /// own selection kept only with Shift. `false` where it takes none.
    pub(super) fn sketch_pick_model(&mut self, x: f64, y: f64, w: f64, h: f64, mods: Mods) -> bool {
        if !self.active().is_some_and(OpenDocument::sketch_picks_model) {
            return false;
        }
        let Some((object, element)) = self.sketch_face_at(x, y, w, h) else {
            return false;
        };
        if !mods.shift
            && let Some(d) = self.active_mut()
        {
            d.drop_sketch_picks();
        }
        let press = gesture::press(mods.keys());
        self.run(
            "selection.set",
            serde_json::json!({
                "object": object.as_str(),
                "element": element.as_str(),
                "extend": mods.shift,
                "gesture": press.gesture.id(),
                "clicks": 1,
            }),
        );
        self.after_sketch_input();
        true
    }

    /// A click with no Shift where the open sketch selects takes the model's
    /// faces and bodies out of the selection, as it does the sketch's own;
    /// on Freeform's Curves, which select with no sketch open, all that is
    /// not theirs (a body stayed selected with the point
    /// clicked, and Delete went for both).
    pub(super) fn sketch_unpick_model(&mut self, mods: Mods) {
        let Some(d) = self.active_mut().filter(|_| !mods.shift) else {
            return;
        };
        if d.sketch_selecting() {
            d.drop_model_picks();
        } else if d.curves_live()
            && !d.curves_armed()
            && !d.tool_card_up()
            && let Some(curves) = d.free_curves().cloned()
        {
            d.selection.items.retain(|i| i.object == curves);
        }
    }

    /// A box in the open sketch that takes nothing of the sketch: the model's
    /// faces or bodies in it, as a box in the model takes them, where the
    /// selection filter takes any.
    pub(super) fn sketch_box_model(
        &mut self,
        a: (f64, f64),
        b: (f64, f64),
        w: f64,
        h: f64,
        extend: bool,
    ) {
        if !self.active().is_some_and(OpenDocument::sketch_picks_model) {
            return;
        }
        let items: Vec<Value> = (self.box_items(a, b, w, h).into_iter())
            .filter_map(|i| {
                let element = i.element?;
                Some(serde_json::json!({
                    "object": i.object.as_str(),
                    "element": element.as_str(),
                }))
            })
            .collect();
        self.run(
            "selection.set",
            serde_json::json!({ "items": items, "extend": extend }),
        );
    }

    /// A body picked by its row in the Outliner while Project Geometry or
    /// Intersection Curve waits: projected, or crossed, whole. `None` while
    /// neither does.
    pub(super) fn waiting_body(
        &mut self,
        name: &ObjectName,
    ) -> Option<Result<(), cad_words::Text>> {
        let d = self
            .active_mut()
            .filter(|d| matches!(d.mode, Mode::Sketch(_)))?;
        let name = d.body_by_name(name)?.name.clone();
        let e = d.editor.as_mut()?;
        let whole = (name, ElementName(String::new()));
        match e.mode {
            EditMode::Project => e.project_elements(vec![whole]),
            EditMode::Intersect { .. } => e.intersect_elements(vec![whole]),
            _ => return None,
        }
        d.hover_element = None;
        self.after_sketch_input();
        Some(Ok(()))
    }

    /// What Project Geometry says to click, by the kinds the selection filter
    /// takes: a click that took nothing.
    pub(super) fn project_prompt(&self) -> cad_words::Msg {
        let f = self
            .active()
            .map_or(cad_tools::Filter::ALL, OpenDocument::filter_in_effect);
        match (f.points || f.edges, f.faces, f.bodies) {
            (false, true, _) => words::SELECT_A_FACE_TO_PROJECT_ITS_EDGES,
            (false, false, true) => words::SELECT_A_BODY_TO_PROJECT_ITS_EDGES,
            (true, false, false) => words::SELECT_A_MODEL_EDGE_OR_VERTEX_TO,
            _ => words::CLICK_A_MODEL_EDGE_VERTEX_OR,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pick_rules_tests::furnish;
    use cad_core::document::OriginPlane;

    const W: f64 = 1200.0;
    const H: f64 = 900.0;
    /// Middles of the box's top and of the flat surface beside it, off the
    /// lines their triangles meet along, and a place with nothing there.
    const TOP: [f64; 3] = [4.0, 3.0, 10.0];
    const SKIN: [f64; 3] = [24.0, 3.0, 5.0];
    const NOTHING: [f64; 3] = [15.0, 25.0, 0.0];

    fn run(s: &mut AppState, id: &str, args: Value) {
        let id = s.commands.get(id).unwrap().id;
        s.execute(id, args).unwrap();
    }

    /// A sketch open on Top, over a box and a flat surface beside it
    /// (`pick_rules_tests::furnish`), seen from above. The mock kernel knows
    /// nothing of the two, so no answer of its is waited for after.
    fn over_a_box() -> AppState {
        let mut s = crate::files::tests::state();
        let d = s.active().unwrap();
        let top = d.plane_object(OriginPlane::Top).unwrap().to_string();
        run(
            &mut s,
            "selection.set",
            serde_json::json!({ "object": top }),
        );
        run(&mut s, "sketch.new", Value::Null);
        s.settle();
        assert!(matches!(s.active().unwrap().mode, Mode::Sketch(_)));
        furnish(&mut s);
        s
    }

    fn at(s: &AppState, p: [f64; 3]) -> (f64, f64) {
        let d = s.active().unwrap();
        d.camera.project(DVec3::from_array(p), W, H).unwrap()
    }

    fn click(s: &mut AppState, p: [f64; 3], shift: bool) {
        let mods = Mods {
            shift,
            ..Mods::default()
        };
        let (x, y) = at(s, p);
        s.sketch_pointer_move(x, y, W, H, mods);
        s.sketch_click(x, y, W, H, mods);
    }

    fn hovered(s: &mut AppState, p: [f64; 3]) -> Option<String> {
        let (x, y) = at(s, p);
        s.sketch_pointer_move(x, y, W, H, Mods::default());
        let d = s.active().unwrap();
        d.hover_element.as_ref().map(|(_, e)| e.to_string())
    }

    fn selected(s: &AppState) -> Vec<String> {
        let mut out: Vec<String> = (s.active().unwrap().selection.items.iter())
            .map(|i| i.element.as_ref().map_or(String::new(), |e| e.to_string()))
            .collect();
        out.sort();
        out
    }

    fn picks(s: &AppState) -> Vec<(String, String)> {
        (s.active().unwrap().picks_for_sketch().into_iter())
            .map(|(o, e)| (o.to_string(), e.to_string()))
            .collect()
    }

    fn whole(names: &[&str]) -> Vec<(String, String)> {
        names
            .iter()
            .map(|n| ((*n).to_owned(), String::new()))
            .collect()
    }

    /// Faces set in a sketch: a click takes the face under it and the hover
    /// lights it, Shift adds, a click on nothing drops them; and until it is
    /// set, a click away from the sketch's curves takes no face.
    #[test]
    fn a_sketch_picks_faces_once_the_filter_is_set_to_them() {
        let mut s = over_a_box();
        assert_eq!(hovered(&mut s, TOP), None);
        click(&mut s, TOP, false);
        assert!(selected(&s).is_empty(), "as a sketch opens");
        run(&mut s, "selection.faces_only", Value::Null);
        assert_eq!(hovered(&mut s, TOP).as_deref(), Some("Face2"));
        click(&mut s, TOP, false);
        assert_eq!(selected(&s), ["Face2"]);
        click(&mut s, SKIN, true);
        assert_eq!(selected(&s), ["Face2", "Face7"]);
        click(&mut s, NOTHING, false);
        assert!(selected(&s).is_empty());
    }

    /// Bodies alone: a face stands for its body, lit whole and selected whole;
    /// what is projected is the body by its name, both bodies the part by its
    /// own, and one of a body's faces short, faces.
    #[test]
    fn a_sketch_picks_bodies_and_projects_each_as_one() {
        let mut s = over_a_box();
        run(&mut s, "selection.bodies_only", Value::Null);
        assert_eq!(hovered(&mut s, TOP).as_deref(), Some("Face2"));
        let lit = s.active().unwrap().tool_hover.clone().unwrap();
        assert_eq!(lit.at.object.as_str(), "Pad#1");
        click(&mut s, TOP, false);
        assert_eq!(selected(&s).len(), 6);
        assert_eq!(picks(&s), whole(&["Pad#1"]));
        let part = s.active().unwrap().state.part.as_ref().unwrap();
        let part = part.name.to_string();
        click(&mut s, SKIN, true);
        assert_eq!(picks(&s), whole(&[&part]));
        // ⌘A, with nothing of the sketch's taken: every body shown
        run(&mut s, "selection.clear", Value::Null);
        assert!(selected(&s).is_empty());
        run(&mut s, "selection.all", Value::Null);
        assert_eq!(picks(&s), whole(&[&part]));
        let d = s.active_mut().unwrap();
        d.selection.items.retain(|i| {
            i.element
                .as_ref()
                .is_some_and(|e| e.as_str() != "Face1" && e.as_str() != "Face7")
        });
        let left = picks(&s);
        assert_eq!(left.len(), 5);
        assert!(
            left.iter()
                .all(|(o, e)| *o == part && e.starts_with("Face"))
        );
    }

    /// With every kind on, the sketch's own curve is taken over the face
    /// behind it, by a click and by a box; away from it the face is, and a
    /// plain click on one drops the other.
    #[test]
    fn the_sketchs_own_come_before_the_face_behind_them() {
        let mut s = over_a_box();
        let d = s.active_mut().unwrap();
        let e = d.editor.as_mut().unwrap();
        e.model.state.geometry.push(cad_sketch::GeometryItem {
            id: cad_sketch::GeoId(0),
            geometry: cad_sketch::Geometry::Line {
                start: [24.0, -20.0],
                end: [24.0, 20.0],
            },
            construction: false,
        });
        run(&mut s, "selection.every_kind", Value::Null);
        // where the line is drawn, on the plane, over the surface behind it
        let on_line = [24.0, 12.0, 0.0];
        click(&mut s, on_line, false);
        let own = |s: &AppState| s.sketch_editor().unwrap().selection.len();
        assert_eq!((own(&s), selected(&s).len()), (1, 0));
        click(&mut s, TOP, false);
        assert_eq!(own(&s), 0);
        assert_eq!(selected(&s), ["Face2"]);
        click(&mut s, on_line, false);
        assert_eq!((own(&s), selected(&s).len()), (1, 0));
        // a crossing box over the line and everything else: the line alone
        s.sketch_box((W - 1.0, H - 1.0), (1.0, 1.0), W, H, false);
        assert_eq!((own(&s), selected(&s).len()), (1, 0));
        // with Faces alone, the faces
        run(&mut s, "selection.faces_only", Value::Null);
        s.sketch_box((W - 1.0, H - 1.0), (1.0, 1.0), W, H, false);
        assert_eq!(own(&s), 0);
        assert!(selected(&s).contains(&"Face2".to_owned()));
        assert!(selected(&s).contains(&"Face7".to_owned()));
    }

    /// Project Geometry waiting takes a face as ever, its switches saying so;
    /// under Bodies alone the body whole, as Intersection Curve does.
    #[test]
    fn what_waits_takes_a_face_or_its_body_whole() {
        for tool in ["sketch.project", "sketch.intersection_curve"] {
            let mut s = over_a_box();
            run(&mut s, tool, Value::Null);
            let d = s.active().unwrap();
            assert!(d.filter_in_effect().faces, "{tool}");
            let part = d.state.part.as_ref().unwrap().name.to_string();
            let (x, y) = at(&s, TOP);
            let taken = |s: &AppState| {
                let (o, e) = s.waiting_face(x, y, W, H).unwrap();
                (o.to_string(), e.to_string())
            };
            assert_eq!(hovered(&mut s, TOP).as_deref(), Some("Face2"), "{tool}");
            assert_eq!(taken(&s), (part, "Face2".to_owned()), "{tool}");
            run(&mut s, "selection.bodies_only", Value::Null);
            hovered(&mut s, TOP);
            assert!(
                s.active().unwrap().tool_hover.is_some(),
                "{tool}: lit whole"
            );
            assert_eq!(taken(&s), ("Pad#1".to_owned(), String::new()), "{tool}");
        }
        // and with Edges alone, nothing on a face
        let mut s = over_a_box();
        run(&mut s, "sketch.project", Value::Null);
        run(&mut s, "selection.edges_only", Value::Null);
        assert_eq!(hovered(&mut s, TOP), None);
        let (x, y) = at(&s, TOP);
        assert_eq!(s.waiting_face(x, y, W, H), None);
    }
}
